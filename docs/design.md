# Design

An open world where you build because you need to. You survive winter in a huge taiga, then expand with more bases and rails. **v0 is one winter.**

## Principles

- It's a block game: simple, block-based mechanics.
- Building is quick. You build with wood, mud, clay and leaves.
- Harsh: storms and scarce food, always on top of hostile mobs.
- Placing blocks must not make mobs trivial, and living in a hole must not be the best strategy. What's against holes is that stone is slow to mine; they aren't made cold on purpose.
- Exploring is risky and hard while encumbered, with resources in different places, so infrastructure pays off.
- Mechanics reward building: crops, furnaces that need space, storage that is a place.
- No grindy chores, like beacons to refuel. Tools do wear out.
- Show, don't tell: no explanatory text on screen. Cold is shown on the view itself, besides the warmth bar.

## Mechanics

- **Weather:** the whole world's, then local differences about 1000 blocks across, then altitude and time of day. Rain, snow and storms follow from that. Snow falls only where it's cold enough, and snowy days are cold, but snow never caps the temperature. You can see weather coming: clouds and wind before a storm, and a dark wall of snow in the distance. Storms can be walked out of.
- **Sky:** the sun stays low all day in winter. The moon has phases, and nights are brighter the fuller it is.
- **Rain:** makes you colder unless you're under a roof. It doesn't put out fires.
- **Heat:** really simulated. Each block has a temperature, with a thermal mass and conductivity by type, and a sweep passes heat along every so often. Rooms are detected automatically, and the air in each is one temperature, with a thermal mass too. Outdoor air has infinite thermal mass. Fires, lit torches, the player and animals give heat.
- **Body heat:** the player makes heat all the time, and loses more of it the colder the air is than a body of 37°C, in proportion. It's the same whether that leaves them warming up or cooling down.
- **Clothes:** a hat, a coat, trousers and boots, of leather or fur. Each makes the body lose a little less heat, and all four 20% less, or 30% of fur, so that a full set of fur is enough above about -7°C. They wear out. Bears and beavers give fur, and bears a lot.
- **Holes:** a room can have holes. A hole is a very bad wall: a small one makes a room a bit colder, and a missing wall makes it nearly as cold as outside.
- **Smoke:** fires make it, and it's seen. It rises: it goes up and out if it can, and otherwise stays in and chokes you. There's no chimney block or check.
- **Food:** all of it goes bad when it's warm, grain included, and keeps while it's frozen. Drying, smoking and salting preserve it. Drying is slow; it works under a roof in any weather, and rain ruins food hung in the open.
- **Hides:** hunting gives hide, which dries to rawhide. That makes windows, which let light in but lose heat, or is smoked to leather.
- **Falling:** hurts more the farther it is, and kills. Water breaks a fall, and deep snow softens it.
- **Structure:** one rule for what's built, dug and generated; natural land isn't exempt, so what's generated must hold. Every material has a weight, which passes to what holds it up, down to the ground, and a strength. Reaching sideways multiplies the load, like a lever: long beams are weak and pillars strong. What's overloaded creaks and drops dust, then falls a block at a time, about one a second, until the rest holds: each time the block that holds nothing else up and is farthest from support, of all that rests on what's overloaded. What nothing holds up falls at once. It hurts if it lands on you. Snow is just weight. Wide mines need props, dirt much sooner than stone; narrow tunnels are safe. A normal small house never needs any thought.
- **Carrying:** a thing weighs as much carried as it does in a structure. There's no limit, but more weight makes you slower and hungrier, makes you sink deeper into snow, and in the end makes you fall through thin ice. Tools don't stack. What a small house's walls take can be carried from nearby; hauling a lot of logs far is hard.
- **Crates:** the one kind of storage. A crate holds one kind of anything, which is seen in it, and weight limits how much. Things weigh the same in it as everywhere else, but don't take up their real size. A crate with something in it can't be pocketed: it's moved by sled, or emptied. There are no log piles.
- **Sleds:** carry about four crates, with what's in them. A sled has no inventory of its own, and weight is the limit. It's great on packed snow and useless in summer. A heavy one breaks through thin ice, but nothing on it is lost for good.
- **Boats:** small ones are built from crafted parts: a keel of up to 10 pieces, ribs 1 to 4 blocks wide that differ by at most 1 from their neighbors, and a hull of hide, which tears on rocks and ice, or of wood, which is heavy. The bow and stern are pointed and empty. Elsewhere there's as much room as it's wide, for seats and crates. Weight makes one sit lower and go slower, and long, narrow ones are fastest. Water gets in only if it's overloaded or torn; there's no pitch or bailing. An uneven load makes it lean, and tips it only if that's really overdone. Nothing in it is lost for good. Empty, it can be dragged over land. Ice stops it, and holds it if the water freezes. Big ships are to be a different system.
- **Dying:** you respawn by your bed. What you carried drops where you died.
- **Animals:** real populations, simulated simply from afar. They eat, breed, starve and wander, also while you're away. Hunting can empty an area until animals wander in from elsewhere. They eat real plants (grass, moss, lichen, berry shrubs, mushrooms), and in winter, when snow buries those, the twigs and bark of real trees, which are visibly stripped. Far away, plants are only counted, but what was eaten is missing when you get there.
- **Sleep:** animals sleep. Chipmunks and bears hibernate: they sleep through winter in a burrow, on fat from autumn. Hares don't.
- **Bears:** hibernate in a cave if there's one near, and otherwise dig a den. They hunt deer and eat berries. Their fat is seen, thin in spring and huge in autumn, and a fat bear gives more meat. One that isn't fat enough when winter starts doesn't hibernate: it hunts you, like wolves do, and starves if it stays thin. They don't die of old age.
- **Burrows:** real holes. Only some kinds of animal dig, and a family reuses its burrow. The dug dirt is a mound by the entrance, which is how you spot one. Burrows cave in now and then, more so in rain, which leaves the ground as it was; animals that still live there dig it out again. Holes that the player dug don't cave in like that. Rats eat food that you stored or dropped. They tunnel through dirt into a pantry, but not through planks or stone.
- **Beavers:** live on lakes and rivers that are too deep to freeze to the bottom, in lodges with a way in from underwater. They fell living trees near the water, mostly birches and hardly any spruce or pine, and eat bark and twigs. They don't hibernate: in winter they stay in the lodge and under the ice, and live off branches they stored underwater. They flee into the water, and leave what the player built alone.
- **Fish:** perch are in all deep water. Pike live in lakes, big and rare, and hunt perch by the same rules as predators on land. Salmon live in the big lakes, and jump.
- **Wolves:** hunt deer, hares and beavers, and come for you when they're hungry. They can't chew stone or wood, and a lit fire scares them anywhere.
- **Torches:** birch bark peeled off a birch, which is stripped for days, and a stick. Lit at a campfire or another torch, they last about 4 minutes, held or on a wall, and rain and snow put them out. They scare wolves, which aren't meant to be the truly scary thing.
- **Spear:** a quick click stabs. Holding the button down and letting go throws it.
- **Off-hand:** holds anything, while the main hand is used.
- **Saved land:** the seed is only used to make land the first time. After that, the saved world is the only truth, for everything: what the player changed counts everywhere. Where land from different versions of the game meets, there's a hard border.
- **Far view:** faraway land is drawn but not simulated.
- **Land:** moss, pale lichen and low berry shrubs under the trees; bright grass only in clearings and by water. Spruces are narrow spires, pines grow on dry, rocky ground, and larches turn gold and drop their needles. Birches and stunted bog trees have a thin log. There are bogs and dead wood.
- **Water:** springs in the hills are blocks that can't be broken, and give a fixed amount all year: small, medium and large ones give 1, 4 and 16 parts. It runs downhill, fills hollows, spills over their lowest edge, and goes on as streams and rivers to a big lake. Those are all at one level, the lowest around; they take any amount and never change. From ponds to big lakes, sizes are one range, small ones common and huge ones rare, scattered in clumps. No other water is made or lost. No currents, unless really simulated. It freezes over into ice in stages, by the heat simulation.
- **Early game:** sticks, grass fiber and rocks make a hatchet. Trunks can't be broken by hand; chopping fells the whole tree. The first night can be survived without one: a stick fire in a hut of leaves and mud. Snow buries sticks, but a few fall on top of it, more after storms, and dead grass gives a little fiber, so nobody is ever stuck.
- **Snow:** stepped layers, eight to a block. It drifts against walls, slides off steep roofs, collapses flat ones, insulates, packs into trails, and lets animals over fences. You shovel it by the layer. A lit fire melts what's near it.
- **Grass in snow:** snow replaces short grass. Taller grass turns snowy until the snow is a block deep, and what's above that stays standing. It regrows from sprouts after the melt.
- **Crafting:** a recipe book without a crafting grid. Groups of recipes are tabs of icons, and a search bar looks in all of them. A toggle hides what you can't make, which is otherwise grayed out.
