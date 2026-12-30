//! Asking a server that runs about its world, from another terminal on the same machine: `taiga-server animals`, or `taiga-server
//! where` and a player. It listens only to that machine, as players aren't to know where all animals and others are. Whoever asks sends one line, and gets text back, after `ANSWER` if it is one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{self, BufRead, BufReader, Read, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::Duration;
use taiga_sim::animals::Kind;
use taiga_sim::census::{Count, Far, Near};
use taiga_sim::chunk::SIZE;
use taiga_sim::regions::SIDE;
use taiga_sim::server::Asker;
use taiga_sim::torus::{AROUND, wrap};
use taiga_sim::{PlayerId, Whereabouts};

/// Where it listens, unless another port is set.
pub const PORT: u16 = 24_545;
/// How long to wait for whoever asks, and for the server, whose ticks can be long.
const PATIENCE: Duration = Duration::from_secs(3);
const ANSWERS_IN: Duration = Duration::from_secs(30);
/// How long a question can be, in bytes.
const LONGEST: u64 = 100;
/// How wide the squares of the map of the world are, and those that most of a kind are in, in blocks.
const WIDE: i32 = 3200;
const SQUARE: i32 = SIDE * SIZE;
const _: () = assert!(AROUND % WIDE == 0 && WIDE % SQUARE == 0);
/// How many of the latter are told.
const MOST: usize = 10;

/// What comes before an answer. Without it, it's why there's none.
const ANSWER: &str = "answer\n";

/// What can be asked.
#[derive(Clone, PartialEq, Debug)]
pub enum Question {
    /// How many animals there are of each kind.
    Animals,
    /// Where those of this kind are.
    Where(Kind),
    /// Where the player is who's called this, or has this ID.
    Player(String),
}

impl Question {
    /// The first words of what can be asked.
    pub const FIRST: [&str; 2] = ["animals", "where"];

    /// `animals`, `animals moose`, or `where` and the name or ID of a player.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut words = text.split_whitespace();
        let first = words.next();
        let name = words.collect::<Vec<_>>().join(" ");
        match first {
            Some("animals") => {}
            Some("where") if name.is_empty() => return Err("where who is? Add the name or ID of a player".into()),
            Some("where") => {
                let question = Self::Player(name);
                let fits = question.text().len() < LONGEST as usize;
                return if fits { Ok(question) } else { Err("that's too long for a name".into()) };
            }
            _ => return Err("it only knows about animals, and where players are".into()),
        }
        let name = name.to_lowercase();
        if name.is_empty() {
            return Ok(Self::Animals);
        }
        Kind::named(&name).map(Self::Where).ok_or_else(|| {
            let all = Kind::ALL.map(Kind::name).join(", ");
            format!("there's no animal called {name}. There are: {all}")
        })
    }

    fn text(&self) -> String {
        match self {
            Self::Animals => "animals".into(),
            Self::Where(kind) => format!("animals {}", kind.name()),
            Self::Player(who) => format!("where {who}"),
        }
    }

    /// `None` if the server has stopped. The text is made here, so that the world doesn't wait for that.
    fn answer(self, asker: &Asker) -> Option<String> {
        match self {
            Self::Animals => asker.ask(|sim| sim.count_animals()).map(|all| table(&all)),
            Self::Where(kind) => {
                let find = move |sim: &taiga_sim::Sim| {
                    (sim.near_animals(kind).collect::<Vec<_>>(), sim.far_animals(kind).collect::<Vec<_>>())
                };
                asker.ask(find).map(|(near, far)| places(kind, &near, &far))
            }
            Self::Player(who) => asker.ask(|sim| sim.whereabouts_of_all()).map(|all| player(&who, &all)),
        }
    }
}

/// Answer whoever asks on this machine, from now on.
pub fn serve(port: u16, asker: Asker) -> io::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let run = move || {
        for stream in listener.incoming() {
            // One at a time. Whether they got it is up to them.
            match stream {
                Ok(stream) => drop(hear(stream, &asker)),
                // As when too many files are open. That may last.
                Err(_) => std::thread::sleep(PATIENCE),
            }
        }
    };
    std::thread::Builder::new().name("ask".into()).spawn(run)?;
    Ok(())
}

fn hear(mut stream: TcpStream, asker: &Asker) -> io::Result<()> {
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    let mut line = String::new();
    BufReader::new((&stream).take(LONGEST)).read_line(&mut line)?;
    let answer = match Question::parse(&line) {
        Ok(question) => {
            question.answer(asker).map_or_else(|| "it's stopping".into(), |text| ANSWER.to_string() + &text)
        }
        Err(error) => error,
    };
    stream.write_all(answer.as_bytes())
}

/// Ask the server that listens at this port of this machine.
pub fn ask(port: u16, question: Question) -> Result<String, String> {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).map_err(|error| {
        format!("no server can be asked at port {port}, or its world isn't ready yet ({error}). --port asks at another")
    })?;
    let mut reply = String::new();
    let mut talk = || {
        stream.set_read_timeout(Some(ANSWERS_IN))?;
        stream.write_all(format!("{}\n", question.text()).as_bytes())?;
        stream.read_to_string(&mut reply)
    };
    talk().map_err(|error| format!("the server didn't answer: {error}"))?;
    answer_in(&reply)
}

/// The answer in what a server sent, or why there's none.
fn answer_in(reply: &str) -> Result<String, String> {
    match reply.strip_prefix(ANSWER) {
        Some(answer) => Ok(answer.into()),
        // It was gone before it said anything.
        None if reply.is_empty() => Err("the server stopped before it answered".into()),
        None => Err(format!("the server didn't answer: {reply}")),
    }
}

/// About how many there are. Less than one is one that's there some of the time.
fn about(count: f64) -> String {
    match count {
        0.0 => "-".into(),
        ..0.5 => "<1".into(),
        _ => format!("{}", count.round()),
    }
}

fn table(all: &[Count]) -> String {
    let mut text = format!("{:<16}{:>9}{:>9}{:>9}{:>9}\n", "", "all", "far", "loaded", "tame");
    for Count { kind, near, tame, far } in all {
        let [near, tame] = [near, tame].map(|count| *count as f64);
        let [all, far, near, tame] = [near + far, *far, near, tame].map(about);
        let _ = writeln!(text, "{:<16}{all:>9}{far:>9}{near:>9}{tame:>9}", kind.name());
    }
    text + "\nTame ones are among the loaded. Where some are: taiga-server animals moose\n"
}

/// The corner to the north-west of the square this wide that a place is in, as z and x.
fn corner([x, z]: [f32; 2], wide: i32) -> (i32, i32) {
    let corner = |v: f32| wrap(v.floor() as i32).div_euclid(wide) * wide;
    (corner(z), corner(x))
}

fn places(kind: Kind, near: &[Near], far: &[Far]) -> String {
    let ones = near.iter().map(|near| ([near.at[0], near.at[2]], 1.0));
    let all = far.iter().map(|far| (far.at, f64::from(far.count))).chain(ones);
    let (mut map, mut squares) = (BTreeMap::new(), BTreeMap::new());
    let mut sum = 0.0;
    for (at, count) in all {
        sum += count;
        *map.entry(corner(at, WIDE)).or_insert(0.0) += count;
        *squares.entry(corner(at, SQUARE)).or_insert(0.0) += count;
    }
    let mut text = format!(
        "{}: {} in the whole world, {} on loaded land\n",
        kind.name(),
        if sum == 0.0 { "none".into() } else { about(sum) },
        near.len()
    );
    if sum == 0.0 {
        return text;
    }

    let _ = writeln!(text, "\nIn each {WIDE} by {WIDE} blocks, from this x and z on. North is up:");
    let corners = || (-AROUND / 2..AROUND / 2).step_by(WIDE as usize);
    let _ = write!(text, "{:>8}", "z \\ x");
    for x in corners() {
        let _ = write!(text, "{x:>8}");
    }
    text.push('\n');
    for z in corners() {
        let _ = write!(text, "{z:>8}");
        for x in corners() {
            let _ = write!(text, "{:>8}", about(map.get(&(z, x)).copied().unwrap_or(0.0)));
        }
        text.push('\n');
    }

    let _ = writeln!(text, "\nThe {SQUARE} by {SQUARE} blocks with the most, around their middle:");
    let mut squares: Vec<_> = squares.into_iter().collect();
    squares.sort_by(|a, b| b.1.total_cmp(&a.1));
    for ((z, x), count) in squares.into_iter().take(MOST) {
        let _ = writeln!(text, "{:>8}  at x {}, z {}", about(count), x + SQUARE / 2, z + SQUARE / 2);
    }

    if !near.is_empty() {
        text.push_str("\nOn loaded land, x / y / z:\n");
    }
    for Near { at: [x, y, z], tame } in near {
        let _ = writeln!(text, "  {x:.0} / {y:.0} / {z:.0}{}", if *tame { "  tame" } else { "" });
    }
    text
}

/// Where whoever has this name or ID is. Several can have the same name, and then it says who's who.
fn player(who: &str, all: &[Whereabouts]) -> String {
    // As it came: with one space between words.
    let plain = |name: &str| name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let id = who.parse::<PlayerId>().ok();
    let found: Vec<_> = all.iter().filter(|p| Some(p.id) == id || plain(&p.name) == plain(who)).collect();
    if found.is_empty() {
        let names: BTreeSet<_> = all.iter().map(|p| p.name.as_str()).collect();
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        let others = if names.is_empty() { "Nobody has yet.".into() } else { format!("These have: {names}") };
        return format!("Nobody called {who} has played here. {others}\n");
    }
    let mut text = String::new();
    for Whereabouts { id, name, at: [x, y, z], is_here, is_dead } in &found {
        let is_here = if *is_here { "online" } else { "offline" };
        let dead = if *is_dead { ", dead" } else { "" };
        let id = if found.len() > 1 { format!("  ID {id}") } else { String::new() };
        let _ = writeln!(text, "{name}: {x:.0} / {y:.0} / {z:.0}  {is_here}{dead}{id}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use taiga_sim::server::{Host, Start};
    use taiga_sim::{Action, Advancements, Character, Client, Guard, Input, Key, MOST_PUBLIC, UNNAMED};

    #[test]
    fn questions_are_understood_and_sent_as_they_were() {
        assert_eq!(Question::parse("animals\n"), Ok(Question::Animals));
        assert_eq!(Question::parse("animals Cave  Spider"), Ok(Question::Where(Kind::CaveSpider)));
        assert_eq!(Question::parse("where  Old Bear"), Ok(Question::Player("Old Bear".into())));
        let longest = ["ÿ".repeat(taiga_sim::character::LONGEST_NAME), PlayerId(u128::MAX).to_string()];
        let others = longest.map(Question::Player).into_iter().chain([Question::Animals]);
        for question in Kind::ALL.map(Question::Where).into_iter().chain(others) {
            assert!(question.text().len() < LONGEST as usize);
            assert_eq!(Question::parse(&question.text()), Ok(question));
        }
        assert!(["where", &format!("where {}", "ÿ".repeat(50))].iter().all(|text| Question::parse(text).is_err()));
        assert!(Question::parse("animals unicorn").unwrap_err().contains("moose"));
        assert!(["", "GET / HTTP/1.1"].iter().all(|text| Question::parse(text).is_err()));
    }

    #[test]
    fn what_is_no_answer_is_not_taken_for_one() {
        assert_eq!(answer_in("answer\nmoose: 3\n"), Ok("moose: 3\n".into()));
        assert!(["", "it's stopping", "ans"].iter().all(|reply| answer_in(reply).is_err()));
    }

    #[test]
    fn less_than_one_is_told_from_none() {
        assert_eq!([0.0, 0.01, 0.5, 1.4, 1234.6].map(about), ["-", "<1", "1", "1", "1235"].map(String::from));
    }

    #[test]
    fn places_are_in_the_square_to_the_south_east_of_its_corner() {
        assert_eq!(corner([10.0, -10.0], WIDE), (-WIDE, 0));
        assert_eq!(corner([-16_000.0, 15_999.9], WIDE), (16_000 - WIDE, -16_000));
        // Past the seam, it's the other side of the world.
        assert_eq!(corner([16_010.0, 0.0], WIDE), (0, -16_000));
    }

    #[test]
    fn it_tells_where_most_are_and_each_that_is_loaded() {
        let far = [Far { at: [-4640.0, 480.0], count: 3.0 }, Far { at: [-4640.0, 480.0], count: 2.0 }];
        let near = [Near { at: [12.4, 71.0, -8.0], tame: true }];
        let text = places(Kind::Moose, &near, &far);
        assert!(text.starts_with("moose: 6 in the whole world, 1 on loaded land\n"), "{text}");
        let most = text.find("       5  at x -4640, z 480\n").expect(&text);
        assert!(most < text.find("       1  at x 160, z -160\n").expect(&text), "{text}");
        assert!(text.ends_with("  12 / 71 / -8  tame\n"), "{text}");
        assert_eq!(places(Kind::Moose, &[], &[]), "moose: none in the whole world, 0 on loaded land\n");
    }

    #[test]
    fn a_player_is_found_by_name_or_id() {
        let one = |id, name: &str, is_here| Whereabouts {
            id: PlayerId(id),
            name: name.into(),
            at: [12.4, 71.0, -8.0],
            is_here,
            is_dead: !is_here,
        };
        let all = [one(1 << 70, "Lamb", true), one(2 << 70, "Old  Bear", false), one(3 << 70, "lamb", false)];
        assert_eq!(player("old bear", &all), "Old  Bear: 12 / 71 / -8  offline, dead\n");
        assert_eq!(player(&all[0].id.to_string(), &all), "Lamb: 12 / 71 / -8  online\n");
        let both = player("Lamb", &all);
        assert!(both.lines().count() == 2 && both.contains(&format!("  ID {}\n", all[2].id)), "{both}");
        assert_eq!(player("Elk", &all), "Nobody called Elk has played here. These have: Lamb, Old  Bear, lamb\n");
        assert_eq!(player("Elk", &[]), "Nobody called Elk has played here. Nobody has yet.\n");
    }

    #[test]
    fn a_server_answers_whether_anyone_is_there_or_not() {
        let host =
            Host::start(Start::Made(1), 1, 0, Guard::default(), MOST_PUBLIC, Advancements::default(), None).unwrap();
        host.ready().unwrap();
        // One that's free.
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
        serve(port, host.asker()).unwrap();
        let all = ask(port, Question::Animals).unwrap();
        assert!(Kind::ALL.iter().all(|kind| all.contains(&format!("\n{} ", kind.name()))), "{all}");
        assert!(ask(port, Question::Where(Kind::Moose)).unwrap().starts_with("moose: "));
        let nobody = ask(port, Question::Player("Zoë".into())).unwrap();
        assert!(nobody.starts_with("Nobody called Zoë "), "{nobody}");

        let mut client = Client::join(&host.address, &Key::from_secret([1; 32]), UNNAMED, None).unwrap();
        client.act(Action::Become(Character { name: "Zoë".into(), ..Character::default() }));
        client.frame(Input::default(), false, 0.02, |_| ());
        let comes_to_be = |end: &str| {
            let zoe = || ask(port, Question::Player("zoë".into())).unwrap();
            let until = Instant::now() + PATIENCE;
            while !zoe().ends_with(end) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(zoe().starts_with("Zoë: ") && zoe().ends_with(end), "{}", zoe());
        };
        comes_to_be("  online\n");
        drop(client);
        comes_to_be("  offline\n");
        host.stopper()();
        host.wait().unwrap();
        assert_eq!(ask(port, Question::Animals), Err("the server didn't answer: it's stopping".into()));
    }
}
