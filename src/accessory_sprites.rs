//! Crisp 2x2-chunky retro pixel-art sprites for all 38 new multi-tier & secret accessories.
//! Every logical pixel becomes a 2x2 block on the 180x158 virtual stage, guaranteeing bold 2px
//! outlines and clean readability at desktop sizes.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::skins::SpriteDef;

pub const ACCESSORY_COLORS: &[(&str, &str)] = &[
    ("accInk", "#111827"),
    ("accWhite", "#f8fafc"),
    ("accCream", "#fef3c7"),
    ("accSilver", "#cbd5e1"),
    ("accGray", "#64748b"),
    ("accDark", "#1e293b"),
    ("accGold", "#fbbf24"),
    ("accGoldHi", "#fef08a"),
    ("accGoldDk", "#b45309"),
    ("accRed", "#ef4444"),
    ("accRedHi", "#fca5a5"),
    ("accRedDk", "#991b1b"),
    ("accOrange", "#f97316"),
    ("accOrangeHi", "#fdba74"),
    ("accOrangeDk", "#c2410c"),
    ("accYellow", "#facc15"),
    ("accYellowHi", "#fef9c3"),
    ("accYellowDk", "#ca8a04"),
    ("accGreen", "#22c55e"),
    ("accGreenHi", "#86efac"),
    ("accGreenDk", "#15803d"),
    ("accLime", "#84cc16"),
    ("accCyan", "#22d3ee"),
    ("accCyanHi", "#a5f3fc"),
    ("accBlue", "#3b82f6"),
    ("accBlueHi", "#93c5fd"),
    ("accBlueDk", "#1d4ed8"),
    ("accPurple", "#9333ea"),
    ("accPurpleHi", "#d8b4fe"),
    ("accPurpleDk", "#581c87"),
    ("accPink", "#ec4899"),
    ("accPinkHi", "#fbcfe8"),
    ("accPinkDk", "#9d174d"),
    ("accBrown", "#92400e"),
    ("accBrownHi", "#d97706"),
    ("accBrownDk", "#451a03"),
    ("accTeal", "#14b8a6"),
];

fn make_2x_sprite(
    keys: &[(&str, &str)],
    anchor_1x: [i32; 2],
    rows_1x: &[&str],
) -> SpriteDef {
    let w1 = rows_1x.iter().map(|r| r.chars().count()).max().unwrap_or(0);
    let mut rows_2x = Vec::with_capacity(rows_1x.len() * 2);
    for r in rows_1x {
        let mut line = String::with_capacity(w1 * 2);
        let mut count = 0usize;
        for ch in r.chars() {
            line.push(ch);
            line.push(ch);
            count += 1;
        }
        while count < w1 {
            line.push('.');
            line.push('.');
            count += 1;
        }
        rows_2x.push(line.clone());
        rows_2x.push(line);
    }
    let mut kmap = HashMap::new();
    for &(k, v) in keys {
        kmap.insert(k.to_string(), v.to_string());
    }
    let mut fmap = HashMap::new();
    fmap.insert("on".to_string(), rows_2x);
    SpriteDef {
        keys: Some(kmap),
        anchor: Some([anchor_1x[0] * 2, anchor_1x[1] * 2]),
        frames: Some(fmap),
        mirror: None,
    }
}

pub static ACCESSORY_SPRITES: LazyLock<HashMap<&'static str, SpriteDef>> = LazyLock::new(|| {
    let mut m = HashMap::new();

    // ========================================================================
    // HEAD SLOT (8 new sprites; 5 legacy are in activity_sprites / procedural)
    // Anchor at bottom-center of hat rim so it sits snugly on `attach_head`.
    // ========================================================================

    // 1. Hard Hat (Overseer Bronze) — bright construction yellow with top ridge & visor
    m.insert(
        "accHardHat",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("y", "accYellow"),
                ("h", "accYellowHi"),
                ("d", "accYellowDk"),
            ],
            [11, 9],
            &[
                "........kkkkkk........",
                ".....kkkhhhyyykkk.....",
                "....khhyyyyyyyyyyk....",
                "...khhhyyyhyyyyyddk...",
                "..khhhyyyyhyyyyyyddk..",
                "..khyyyyyyhyyyyyyddk..",
                ".khyyyyyyyyyyyyyyyddk.",
                "kkkkkkkkkkkkkkkkkkkkkk",
                ".kddddddddddddddddddk.",
                "..kkkkkkkkkkkkkkkkkk..",
            ],
        ),
    );

    // 2. Headband (Typist Bronze) — sporty crimson sweatband with knot tails
    m.insert(
        "accHeadband",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("r", "accRed"),
                ("h", "accRedHi"),
                ("d", "accRedDk"),
                ("w", "accWhite"),
            ],
            [10, 6],
            &[
                "..kkkkkkkkkkkkkkkkkk....",
                ".khhrrrrrrrrrrrrrrddkk..",
                ".krrrwwrrrrrrrrrrrddrk..",
                ".kddddddddddddddddkkrrk.",
                "..kkkkkkkkkkkkkkkk..krk.",
                ".....................kk.",
            ],
        ),
    );

    // 3. Flight Helmet (Astronaut Bronze) — brown leather aviator cap + brass goggles
    m.insert(
        "accFlightHelmet",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBrown"),
                ("h", "accBrownHi"),
                ("d", "accBrownDk"),
                ("g", "accGold"),
                ("c", "accCyan"),
                ("w", "accWhite"),
            ],
            [11, 10],
            &[
                "......kkkkkkkkkk......",
                "....kkhhbbbbbbddkk....",
                "...khhbbbbbbbbbbddk...",
                "..khbbggggbbggggbbdk..",
                "..kbbgwccgbbgwccgbbk..",
                "..kbbgccggbbgccggbbk..",
                ".kbbddggggbbggggddbbk.",
                ".kbbddddbbbbbbddddbbk.",
                ".kbbk..kkkkkkkk..kbbk.",
                "..kk..............kk..",
            ],
        ),
    );

    // 4. Beret (Reporter Bronze) — tilted classic charcoal-red press beret with stem
    m.insert(
        "accBeret",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("r", "accRed"),
                ("h", "accRedHi"),
                ("d", "accRedDk"),
                ("b", "accDark"),
            ],
            [10, 8],
            &[
                ".........kkk..........",
                "....kkkkkrrdkkkk......",
                "..kkhhhrrrrrrrrrkk....",
                ".khhrrrrrrrrrrrrrrk...",
                ".khrrrrrrrrrrrrrrddk..",
                "..krrrrrrrrrrrrrddk...",
                "...kkbbbbbbbbbbbbkk...",
                ".....kkkkkkkkkkkk.....",
            ],
        ),
    );

    // 5. Bucket (Secret: Seen It All) — galvanized steel bucket tilted on head
    m.insert(
        "accBucket",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("g", "accGray"),
                ("d", "accDark"),
            ],
            [9, 10],
            &[
                "....kkkkkkkkkk....",
                "...kwwssssssggk...",
                "...kwsssssssggk...",
                "..kwwssssssssggk..",
                "..kwssggggssssgk..",
                "..kwwssssssssggk..",
                ".kwwssssssssssggk.",
                ".kddggggggggggddk.",
                "kkkkkkkkkkkkkkkkkk",
                ".kggggggggggggggk.",
                "..kkkkkkkkkkkkkk..",
            ],
        ),
    );

    // 6. Bandage (Secret: Ricochet) — white head wrap with red cross
    m.insert(
        "accBandage",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("w", "accWhite"),
                ("s", "accSilver"),
                ("r", "accRed"),
            ],
            [10, 7],
            &[
                "....kkkkkkkkkkkk....",
                "..kkwwwwwwwwwwwwkk..",
                ".kwwwwwrrwwwwwwsswk.",
                ".kwwwwrrrrwwwwssssk.",
                ".kwwwwwrrwwwwsssssk.",
                ".kssssssssssssssssk.",
                "..kkkkkkkkkkkkkkkk..",
            ],
        ),
    );

    // 7. Tangerine (Secret: Zen Day) — juicy orange tangerine with fresh green leaf
    m.insert(
        "accTangerine",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("o", "accOrange"),
                ("h", "accOrangeHi"),
                ("d", "accOrangeDk"),
                ("g", "accGreen"),
                ("l", "accGreenHi"),
            ],
            [6, 9],
            &[
                "......kkkk..",
                ".....kllggk.",
                "...kkkkggkk.",
                "..khhoooook.",
                ".khhoooooook",
                ".khooooooook",
                ".koooooooddk",
                "..kdooooddk.",
                "...kkkkkkk..",
            ],
        ),
    );

    // 8. Party Hat (Secret: Happy New Year) — striped festive cone with fluffy pom-pom
    m.insert(
        "accPartyHat",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("y", "accYellow"),
                ("w", "accWhite"),
                ("p", "accPink"),
                ("c", "accCyan"),
                ("b", "accBlue"),
            ],
            [8, 11],
            &[
                "......kkkk......",
                ".....kwwyyk.....",
                "......kppk......",
                ".....kppppk.....",
                "....kppccppk....",
                "....kcccccck....",
                "...kccyycccck...",
                "..kcyyyyyycck...",
                "..kbbbbbbbbbbk..",
                ".kbbppbbppbbppk.",
                ".kkkkkkkkkkkkkk.",
            ],
        ),
    );

    // ========================================================================
    // HAND SLOT (20 new sprites)
    // Designed for right side (flipped horizontally automatically on left side).
    // Anchor near middle-left where the pet holds it.
    // ========================================================================

    // 9. Prayer Beads (Zen Breaks Silver) — handheld wooden rosary loop with gold tassel
    m.insert(
        "accPrayerBeads",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBrown"),
                ("h", "accBrownHi"),
                ("d", "accBrownDk"),
                ("g", "accGold"),
                ("r", "accRed"),
            ],
            [2, 4],
            &[
                "..kkkk..",
                ".khhbbk.",
                "khk..kbk",
                "kdk..kdk",
                "khk..kbk",
                "kdk..kdk",
                ".kbbddk.",
                "..kggk..",
                "..krrk..",
                ".krrrrk.",
                "..kkkk..",
            ],
        ),
    );

    // 10. Whistle (Overseer Silver) — handheld referee whistle with compact blue wrist loop
    m.insert(
        "accWhistle",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("g", "accGray"),
                ("b", "accBlue"),
            ],
            [3, 5],
            &[
                "....kkkkkk..",
                "..kkwwsssggk",
                ".kbkwwssssgk",
                "kb.kssggggkk",
                "kb.kkssssk..",
                ".kbbkggggk..",
                "..kk.kkkk...",
            ],
        ),
    );

    // 11. Golden Keycap (Typist Gold) — gleaming sculpted mechanical keycap held in hand
    m.insert(
        "accGoldKeyNecklace",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("g", "accGold"),
                ("h", "accGoldHi"),
                ("d", "accGoldDk"),
                ("w", "accWhite"),
            ],
            [3, 6],
            &[
                "..kkkkkk..",
                ".khhhhhhk.",
                "khwwhhhhgk",
                "khwggggggk",
                "khggddgggk",
                "khggggggdk",
                "kggggggddk",
                "kddddddddk",
                ".kkkkkkkk.",
            ],
        ),
    );

    // 12. Press Badge (Reporter Gold) — crisp handheld PRESS pass card with top clip
    m.insert(
        "accPressBadge",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBlue"),
                ("w", "accWhite"),
                ("c", "accCyan"),
                ("r", "accRed"),
                ("g", "accGray"),
                ("s", "accSilver"),
            ],
            [2, 6],
            &[
                "...kkkk...",
                "..kssssk..",
                ".kkkkkkkk.",
                "kbbbbbbbbk",
                "krrrrrrrrk",
                "kwwccwwggk",
                "kwwccwwggk",
                "kwwwwggggk",
                "kwwwwwwwwk",
                ".kkkkkkkk.",
            ],
        ),
    );

    // 13. Lifebuoy (Secret: Seasick) — bold red & white rescue ring held at the side
    m.insert(
        "accLifebuoy",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("r", "accRed"),
                ("h", "accRedHi"),
                ("w", "accWhite"),
                ("s", "accSilver"),
            ],
            [3, 6],
            &[
                "...kkkkkk...",
                ".kkhhrrwwkk.",
                ".khhrrrrwwk.",
                "kwwkkkkkkrrk",
                "kwwk....krrk",
                "krrk....kwwk",
                "krrk....kssk",
                "krrkkkkkkssk",
                ".kssrrrrssk.",
                ".kkssrrsskk.",
                "...kkkkkk...",
            ],
        ),
    );

    // 14. Measuring Tape (Secret: Couturier) — coiled yellow tailor tape with unrolled ribbon
    m.insert(
        "accTapeMeasure",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("y", "accYellow"),
                ("h", "accYellowHi"),
                ("d", "accYellowDk"),
            ],
            [3, 5],
            &[
                "..kkkkkk...",
                ".khhhyyyk..",
                "khykkykyyk.",
                "kyk..kydyk.",
                "kydkkykyyk.",
                ".kyyyyyyyk.",
                "..kkkkkykdk",
                "......kyyyk",
                "......kykdk",
                "......kdddk",
                ".......kkk.",
            ],
        ),
    );

    // 18. Gentleman's Cane (Veteran Gold)
    m.insert(
        "accCane",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("g", "accGold"),
                ("h", "accGoldHi"),
                ("b", "accBrown"),
                ("d", "accBrownDk"),
            ],
            [3, 8],
            &[
                "..kkkkkk..",
                ".khhggggk.",
                ".kgkkkkggk",
                ".kk...kggk",
                "......kbbk",
                "......kbdk",
                "......kbdk",
                "......kbdk",
                "......kbdk",
                "......kbdk",
                "......kbdk",
                "......kbdk",
                "......kggk",
                ".......kk.",
            ],
        ),
    );

    // 19. Energy Drink Can (Vibecoder Gold)
    m.insert(
        "accEnergyCan",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("s", "accSilver"),
                ("l", "accLime"),
                ("g", "accGreenHi"),
            ],
            [4, 6],
            &[
                "..kkkkk..",
                ".ksssssk.",
                ".kdddddk.",
                ".kddlgdk.",
                ".kdlggdk.",
                ".kddlgdk.",
                ".kdllddk.",
                ".kdddddk.",
                ".ksssssk.",
                "..kkkkk..",
            ],
        ),
    );

    // 20. Cup of Tea (Zen Breaks Gold)
    m.insert(
        "accTeaCup",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("w", "accWhite"),
                ("s", "accSilver"),
                ("g", "accGreen"),
                ("l", "accGreenHi"),
            ],
            [5, 7],
            &[
                "...s..s....",
                "..s..s.....",
                ".kkkkkkkk..",
                "kggllggggk.",
                "kwwwwwwwwkk",
                "kwwggggwwkk",
                "kwwwwwwwwkk",
                ".kwwsssswk.",
                "..kkkkkkk..",
            ],
        ),
    );

    // 21. Feather Duster (Tidy Master Silver)
    m.insert(
        "accFeatherDuster",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("p", "accPink"),
                ("h", "accPinkHi"),
                ("c", "accCyan"),
                ("b", "accBrown"),
                ("y", "accYellow"),
            ],
            [4, 9],
            &[
                "....kkkk....",
                "..kkhhppkk..",
                ".khhppccppk.",
                ".kppccccppk.",
                "..kppccppk..",
                "...kkyykk...",
                "....kbbk....",
                "....kbbk....",
                "....kbbk....",
                "....kbbk....",
                ".....kk.....",
            ],
        ),
    );

    // 22. Golden Broom (Tidy Master Gold)
    m.insert(
        "accGoldenBroom",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("g", "accGold"),
                ("h", "accGoldHi"),
                ("d", "accGoldDk"),
                ("r", "accRed"),
                ("w", "accWhite"),
            ],
            [5, 8],
            &[
                ".......kk...",
                "......khhk..",
                ".....khhgk..",
                "....khhgk...",
                "...khhgk....",
                "...krrrk....",
                "..kgggggk...",
                ".kghggdggk..",
                "kghggdggggk.",
                "kggdggggdgk.",
                ".kkkkkkkkk..",
                ".........w..",
            ],
        ),
    );

    // 23. Vinyl Record (Meloman Gold) — high-contrast glossy vinyl grooves + crimson label
    m.insert(
        "accVinyl",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("s", "accSilver"),
                ("g", "accGray"),
                ("r", "accRed"),
                ("w", "accWhite"),
            ],
            [6, 6],
            &[
                "...kkkkkk...",
                ".kkssggddkk.",
                ".ksgddddgdk.",
                "ksdddrrddddk",
                "kgddrrrrdddk",
                "kdddrwwrddgk",
                "kdddrrrrddsk",
                "kddddrrddssk",
                ".kdgddddgsk.",
                ".kkddggsskk.",
                "...kkkkkk...",
            ],
        ),
    );

    // 24. Clipboard Tablet (Overseer Gold)
    m.insert(
        "accClipboardTablet",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBrown"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("g", "accGreen"),
                ("d", "accGray"),
            ],
            [5, 6],
            &[
                "...kkkk...",
                ".kksssskk.",
                "kbwwwwwwbk",
                "kbwggddwbk",
                "kbwwwwwwbk",
                "kbwggddwbk",
                "kbwwwwwwbk",
                "kbwggddwbk",
                "kbbbbbbbbk",
                ".kkkkkkkk.",
            ],
        ),
    );

    // 25. Walkie-Talkie (Overseer Platinum) — bright tactical body + glowing cyan/green screen
    m.insert(
        "accWalkieTalkie",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("g", "accGray"),
                ("s", "accSilver"),
                ("e", "accGreenHi"),
                ("c", "accCyan"),
                ("y", "accYellow"),
            ],
            [4, 8],
            &[
                ".....kk..",
                ".....ksk.",
                ".....ksk.",
                ".kkkkkkk.",
                ".ksssssk.",
                ".ksccesk.",
                ".kgggggk.",
                ".kgsysgk.",
                ".kgggggk.",
                ".kdddddk.",
                "..kkkkk..",
            ],
        ),
    );

    // 26. Hand Gripper (Typist Silver)
    m.insert(
        "accHandGripper",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("r", "accRed"),
                ("d", "accRedDk"),
            ],
            [5, 5],
            &[
                "...kkkk...",
                "..kwwssk..",
                "..kskksk..",
                ".krrkkrrk.",
                ".krdkkdrk.",
                "krrk..krrk",
                "krdk..kdrk",
                "kddk..kddk",
                ".kk....kk.",
            ],
        ),
    );

    // 27. Camera (Reporter Silver) — retro silver-top SLR with bright cyan lens
    m.insert(
        "accCamera",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("g", "accGray"),
                ("s", "accSilver"),
                ("c", "accCyan"),
                ("w", "accWhite"),
                ("r", "accRed"),
            ],
            [6, 5],
            &[
                "...kkkkkk...",
                ".kkwwwwsskk.",
                "ksssrssssssk",
                "kgggkkkkgggk",
                "kggkwccckggk",
                "kggkcccckggk",
                "kgggkkkkgggk",
                "kggggggggggk",
                ".kkkkkkkkkk.",
            ],
        ),
    );

    // 28. Flashlight (Night Owl Silver)
    m.insert(
        "accFlashlight",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("y", "accYellow"),
                ("h", "accYellowHi"),
                ("r", "accRed"),
            ],
            [4, 5],
            &[
                "........hh..",
                "......hhhhh.",
                ".kkkkkkkkhh.",
                "kdddrddyykhh",
                "kddddddyykhh",
                ".kkkkkkkkhh.",
                "......hhhhh.",
                "........hh..",
            ],
        ),
    );

    // 29. BSOD Sign ":(" (Secret: Blue Screen)
    m.insert(
        "accBsodSign",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBlue"),
                ("w", "accWhite"),
                ("h", "accBrown"),
            ],
            [6, 9],
            &[
                ".kkkkkkkkkk.",
                "kbbbbbbbbbbk",
                "kbwbbwbbbbbk",
                "kbbbbbbbbbbk",
                "kbbbwbbbwbbk",
                "kbwbbwwwbbbk",
                "kbbbbbbbbbbk",
                ".kkkkhhkkkk.",
                "....khhk....",
                "....khhk....",
                "....khhk....",
                ".....kk.....",
            ],
        ),
    );

    // 30. Flower (Secret: Word of Honor)
    m.insert(
        "accFlower",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("p", "accPink"),
                ("h", "accPinkHi"),
                ("y", "accYellow"),
                ("g", "accGreen"),
                ("l", "accGreenHi"),
            ],
            [5, 8],
            &[
                "...kkkk...",
                ".kkhhppkk.",
                "khppyypppk",
                "kppyyyyppk",
                ".kkppppkk.",
                "...kkkk...",
                "....kgk...",
                "..kklgk...",
                "...kkgk...",
                "....kgk...",
                ".....k....",
            ],
        ),
    );

    // 31. Suitcase (Secret: Welcome Back)
    m.insert(
        "accSuitcase",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("b", "accBrown"),
                ("h", "accBrownHi"),
                ("d", "accBrownDk"),
                ("g", "accGold"),
                ("c", "accCyan"),
                ("r", "accRed"),
            ],
            [6, 5],
            &[
                "...kkkkkk...",
                "..kdkkkkdk..",
                ".kkkkkkkkkk.",
                "kggbbbbbbggk",
                "kbbhhbbccbbk",
                "kbbbbbbccbbk",
                "kbbrrbbbbddk",
                "kggddddddggk",
                ".kkkkkkkkkk.",
            ],
        ),
    );

    // ========================================================================
    // BACK SLOT (10 new sprites)
    // Paired flank sprites (speakers, turbine, jetpack, extra_paws, cape, mantle, lotus)
    // represent the RIGHT wing/flank and are drawn on BOTH sides adapted to body width!
    // Single-piece sprites (shoulder_drone, parachute, tripod) are drawn as whole units.
    // ========================================================================

    // 32. Cape (Veteran Platinum) — right flank wing of royal crimson cape
    m.insert(
        "accCape",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("r", "accRed"),
                ("h", "accRedHi"),
                ("d", "accRedDk"),
                ("g", "accGold"),
            ],
            [1, 8],
            &[
                "kkk.........",
                "kggkk.......",
                "krrrkk......",
                "krrrrkk.....",
                "krrhrrkk....",
                "krrrrrrkk...",
                "krrrrrrrkk..",
                "krrrrddrrk..",
                "krrrrddrrrk.",
                "krrrrrddrrk.",
                "krrrrrdddrrk",
                "kddddddddrrk",
                "kkkkkkkkkkkk",
            ],
        ),
    );

    // 33. Shoulder Drone (Vibecoder Platinum) — floating cyber quadcopter
    m.insert(
        "accShoulderDrone",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("d", "accDark"),
                ("c", "accCyan"),
                ("w", "accWhite"),
                ("p", "accPurple"),
            ],
            [7, 5],
            &[
                "kkkk......kkkk",
                ".ksk......ksk.",
                "..kkkkkkkkkk..",
                "..kssddddssk..",
                ".ksddwccddssk.",
                ".ksddccccddsk.",
                "..kppddddppk..",
                "...kkkkkkkk...",
            ],
        ),
    );

    // 34. Lotus (Zen Breaks Platinum) — right petal fan behind body
    m.insert(
        "accLotus",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("p", "accPink"),
                ("h", "accPinkHi"),
                ("d", "accPinkDk"),
                ("g", "accGreen"),
            ],
            [1, 7],
            &[
                "....kkk.....",
                "..kkhhpk....",
                ".khhpppk....",
                "kpppppkk....",
                "kppddppkkk..",
                "kppppppphhk.",
                "kppddppppppk",
                "kppppddppppk",
                "kggddppppdk.",
                "kgggggkkkk..",
                "kkkkkk......",
            ],
        ),
    );

    // 35. Royal Mantle (Tidy Master Platinum) — purple velvet + spotted ermine flank
    m.insert(
        "accRoyalMantle",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("p", "accPurple"),
                ("h", "accPurpleHi"),
                ("d", "accPurpleDk"),
                ("w", "accWhite"),
                ("g", "accGold"),
            ],
            [1, 8],
            &[
                "kkkk........",
                "kggwkk......",
                "kppwwkk.....",
                "kpppwwkk....",
                "kpphppwwk...",
                "kppppppwwk..",
                "kppppppkwk..",
                "kpppddppwwk.",
                "kpppddppwwk.",
                "kppppdddwwk.",
                "kppppdddwwk.",
                "kwwwwwwwwwk.",
                "kkkkkkkkkkk.",
            ],
        ),
    );

    // 36. Speakers (Meloman Platinum) — bold twin studio monitor speaker
    m.insert(
        "accSpeakers",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("g", "accGray"),
                ("s", "accSilver"),
                ("c", "accCyan"),
            ],
            [1, 8],
            &[
                "kkkkkkkkkk",
                "kggggggggk",
                "kgdkkkkdgk",
                "kgksssskgk",
                "kgksccskgk",
                "kgdkkkkdgk",
                "kggggggggk",
                "kgkkkkkkgk",
                "kgksssskgk",
                "kgkscgskgk",
                "kgksssskgk",
                "kgkkkkkkgk",
                "kggggggggk",
                "kkkkkkkkkk",
            ],
        ),
    );

    // 37. Turbine (Typist Platinum) — right-side chrome turbo booster with blue flame
    m.insert(
        "accTurbine",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("g", "accGray"),
                ("c", "accCyan"),
                ("b", "accBlue"),
            ],
            [1, 5],
            &[
                ".kkkkkk....",
                "kwwsssskk..",
                "kssssssggk.",
                "kssggssggk.",
                "kggggggggk.",
                ".kkkkkkkcc.",
                ".......ccbb",
                "........cbb",
                ".........b.",
            ],
        ),
    );

    // 38. Parachute (Astronaut Gold) — open striped canopy billowing behind & above
    m.insert(
        "accParachute",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("r", "accRed"),
                ("w", "accWhite"),
                ("b", "accBlue"),
                ("s", "accSilver"),
            ],
            [13, 12],
            &[
                "......kkkkkkkkkkkkkk......",
                "...kkkrrrwwwwwwwwrrrkkk...",
                "..krrrrrwwwwwwwwwwrrrrrk..",
                ".krrrrrwwwbbbbbbwwwrrrrrk.",
                "krrrrrwwwbbbbbbbbwwwrrrrrk",
                "krrrrrwwwbbbbbbbbwwwrrrrrk",
                "kkkkkkkkkkkkkkkkkkkkkkkkkk",
                "..ks.......k..k.......sk..",
                "...ks......k..k......sk...",
                "....ks.....k..k.....sk....",
                ".....ks....k..k....sk.....",
                "......ks...k..k...sk......",
            ],
        ),
    );

    // 39. Jetpack (Astronaut Platinum) — right-side metallic rocket booster with fiery exhaust
    m.insert(
        "accJetpack",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("g", "accGray"),
                ("r", "accRed"),
                ("o", "accOrange"),
                ("y", "accYellow"),
            ],
            [1, 7],
            &[
                "..kkkk....",
                ".krrssk...",
                "kwwssssk..",
                "kwwssssk..",
                "kssrrssk..",
                "kssssggk..",
                "kssssggk..",
                "kggggggk..",
                ".kkkkkk...",
                "..koyk....",
                "..oyyo....",
                "...oo.....",
            ],
        ),
    );

    // 40. Tripod (Reporter Platinum) — metallic silver photographer tripod legs
    m.insert(
        "accTripod",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("d", "accDark"),
                ("g", "accGray"),
                ("s", "accSilver"),
                ("w", "accWhite"),
                ("y", "accGold"),
            ],
            [1, 10],
            &[
                "kkkkkk....",
                "kyywwk....",
                "kssssk....",
                ".kkssk....",
                "..kwsk....",
                "...kwsk...",
                "...kwsk...",
                "....kwsk..",
                "....kwsk..",
                ".....kwsk.",
                ".....kwsk.",
                "......kggk",
                "......kkkk",
            ],
        ),
    );

    // 41. Extra Paws (Secret: Multitasker) — right-side skin-tinted extra pixel paw!
    m.insert(
        "accExtraPaws",
        make_2x_sprite(
            &[
                ("k", "accInk"),
                ("m", "main"),
                ("h", "light"),
            ],
            [1, 5],
            &[
                "....kkkk..",
                "...khhmmk.",
                "..khhmmmmk",
                ".kkmmmmmmk",
                "kmmmmmkk..",
                "kmmmmk....",
                ".kkkk.....",
            ],
        ),
    );

    m
});
