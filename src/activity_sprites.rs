use std::collections::HashMap;
use std::sync::LazyLock;

use crate::skins::SpriteDef;

pub const ACTIVITY_PROP_COLORS: &[(&str, &str)] = &[
    ("propInk", "#111827"),
    ("propWhite", "#f8fafc"),
    ("propGray", "#94a3b8"),
    ("propDark", "#334155"),
    ("propKeyHi", "#38bdf8"),
    ("propRed", "#ef4444"),
    ("propCyan", "#22d3ee"),
    ("propGold", "#fbbf24"),
    ("propCream", "#fef3c7"),
    ("propWood", "#a16207"),
    ("propWoodHi", "#ca8a04"),
    ("propStraw", "#eab308"),
    ("propStrawDk", "#a16207"),
    ("propGreen", "#4ade80"),
    ("propCoffee", "#78350f"),
    ("propPaper", "#e2e8f0"),
    ("propBook", "#3b82f6"),
    ("propBookDk", "#1d4ed8"),
    ("propGoldHi", "#fde68a"),
    ("propGoldDk", "#b45309"),
    ("propNight", "#1e3a8a"),
    ("propNightHi", "#3b82f6"),
];

fn pad_rows(rows: &[&str], width: usize) -> Vec<String> {
    rows.iter()
        .map(|r| {
            let mut s: String = r.chars().take(width).collect();
            while s.chars().count() < width {
                s.push('.');
            }
            s
        })
        .collect()
}

fn make_sprite(
    keys: &[(&str, &str)],
    anchor: [i32; 2],
    frames: &[(&str, Vec<String>)],
) -> SpriteDef {
    let mut kmap = HashMap::new();
    for &(k, v) in keys {
        kmap.insert(k.to_string(), v.to_string());
    }
    let mut fmap = HashMap::new();
    for (fk, rows) in frames {
        fmap.insert((*fk).to_string(), rows.clone());
    }
    SpriteDef {
        keys: Some(kmap),
        anchor: Some(anchor),
        frames: Some(fmap),
        mirror: None,
    }
}

pub static DEFAULT_ACTIVITY_SPRITES: LazyLock<HashMap<&'static str, SpriteDef>> =
    LazyLock::new(|| {
        let mut m = HashMap::new();

        m.insert(
            "propKeyboard",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("d", "propDark"),
                    ("g", "propGray"),
                    ("w", "propWhite"),
                    ("c", "propKeyHi"),
                    ("p", "main"),
                    ("h", "light"),
                ],
                [26, 10],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "..................................kkkkkk............",
                                ".................................kphhhppk...........",
                                ".................................kppppppk...........",
                                "............kkkkkk................kkkkkk............",
                                "...........kphhhppk.................................",
                                "..kkkkkkkkkkppppppkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk..",
                                ".kdddddddddkkkkkkkddddddddddddddddddddddddddddddddk.",
                                ".kdd.gg.gg.cc.cc.gg.gg.gg.gg.gg.gg.gg.gg.gg.gg.dddk.",
                                ".kdd.gg.gg.cc.cc.gg.gg.gg.gg.gg.gg.gg.gg.gg.gg.dddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                ".kddd.gg.gg.ww.gg.gg.gg.gg.gg.gg.gg.gg.gg.gg.g.dddk.",
                                ".kddd.gg.gg.ww.gg.gg.gg.gg.gg.gg.gg.gg.gg.gg.g.dddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                ".kdddd.gg.gg.gggggggggggggggggggggg.gg.gg.gg.dddddk.",
                                ".kdddd.gg.gg.gggggggggggggggggggggg.gg.gg.gg.dddddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk..",
                            ],
                            52,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "............kkkkkk..................................",
                                "...........kphhhppk.................................",
                                "...........kppppppk.................................",
                                "............kkkkkk................kkkkkk............",
                                ".................................kphhhppk...........",
                                "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkppppppkkkkkkkkkk..",
                                ".kdddddddddddddddddddddddddddddddkkkkkkkddddddddddk.",
                                ".kdd.gg.gg.gg.gg.gg.gg.gg.gg.gg.cc.cc.gg.gg.gg.dddk.",
                                ".kdd.gg.gg.gg.gg.gg.gg.gg.gg.gg.cc.cc.gg.gg.gg.dddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                ".kddd.gg.gg.gg.gg.gg.gg.gg.gg.ww.gg.gg.gg.gg.g.dddk.",
                                ".kddd.gg.gg.gg.gg.gg.gg.gg.gg.ww.gg.gg.gg.gg.g.dddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                ".kdddd.gg.gg.gggggggggggggggggggggg.gg.cc.gg.dddddk.",
                                ".kdddd.gg.gg.gggggggggggggggggggggg.gg.cc.gg.dddddk.",
                                ".kddddddddddddddddddddddddddddddddddddddddddddddddk.",
                                "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk..",
                            ],
                            52,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propBroom",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("w", "propWood"),
                    ("h", "propWoodHi"),
                    ("s", "propStraw"),
                    ("d", "propStrawDk"),
                    ("r", "propRed"),
                    ("u", "propWhite"),
                ],
                [13, 20],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "..................kkk.....",
                                ".................khhk.....",
                                "................khhwk.....",
                                "...............khhwk......",
                                "..............khhwk.......",
                                ".............khhwk........",
                                "............khhwk.........",
                                "...........khhwk..........",
                                "..........khhwk...........",
                                ".........khhwk............",
                                "........khhwk.............",
                                ".......khhwk..............",
                                "......khhwk...............",
                                ".....khhwk................",
                                "....krrrrk................",
                                "...krrrrrrk...............",
                                "..kssddssssk..............",
                                ".kssddssssddk.............",
                                ".kssddssssddk.............",
                                "kssddssssddssk............",
                                "kssddssssddssk............",
                                "kssddssssddssk...uu.......",
                                ".kssddssssddk...uuuu......",
                                "..kkkkkkkkkk.....uu.......",
                                "..........................",
                            ],
                            26,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                ".....kkk..................",
                                ".....khhk.................",
                                ".....kwhhk................",
                                "......kwhhk...............",
                                ".......kwhhk..............",
                                "........kwhhk.............",
                                ".........kwhhk............",
                                "..........kwhhk...........",
                                "...........kwhhk..........",
                                "............kwhhk.........",
                                ".............kwhhk........",
                                "..............kwhhk.......",
                                "...............kwhhk......",
                                "................kwhhk.....",
                                "................krrrrk....",
                                "...............krrrrrrk...",
                                "..............kssssddssk..",
                                ".............kddssssddssk.",
                                ".............kddssssddssk.",
                                "............kssddssssddssk",
                                "............kssddssssddssk",
                                ".......uu...kssddssssddssk",
                                "......uuuu...kddssssddssk.",
                                ".......uu.....kkkkkkkkkk..",
                                "..........................",
                            ],
                            26,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propPopcorn",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("r", "propRed"),
                    ("w", "propWhite"),
                    ("g", "propGold"),
                    ("c", "propCream"),
                ],
                [11, 14],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "......................",
                                "......kkk...kkk.......",
                                ".....kccgk.kccgk......",
                                "...kkkgggkkkgggkkk....",
                                "..kccggggccggggccgk...",
                                "..kggcccggggcccgggk...",
                                "..kkkkkkkkkkkkkkkkkk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                ".....kkkkkkkkkkkk.....",
                            ],
                            22,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                ".........kkk..........",
                                "........kccgk.........",
                                ".....kkk.kkk.kkk......",
                                "...kkccgkkkkkccgkk....",
                                "..kccggggccggggccgk...",
                                "..kggcccggggcccgggk...",
                                "..kkkkkkkkkkkkkkkkkk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "..krrwwrrwwrrwwrrwwk..",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "...krrwwrrwwrrwwrrk...",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                "....krrwwrrwwrrwwk....",
                                ".....kkkkkkkkkkkk.....",
                            ],
                            22,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propCoffee",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("w", "propWhite"),
                    ("g", "propGray"),
                    ("b", "propCoffee"),
                ],
                [10, 14],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "......gg...gg.......",
                                ".....gg...gg........",
                                "......gg...gg.......",
                                ".......gg...gg......",
                                "....................",
                                "...kkkkkkkkkkkk.....",
                                "..kbbbbbbbbbbbbk....",
                                "..kwwwwwwwwwwwwkkk..",
                                "..kwwwwwwwwwwwwk.wk.",
                                "..kwwggggwwwwwwk.wk.",
                                "..kwwggggwwwwwwk.wk.",
                                "..kwwwwwwwwwwwwk.wk.",
                                "..kwwwwwwwwwwwwkkk..",
                                "..kwwwwwwwwwwwwk....",
                                "..kwwwwwwwwwwwwk....",
                                "...kwwwwwwwwwwk.....",
                                "....kkkkkkkkkk......",
                            ],
                            20,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                ".....gg...gg........",
                                "......gg...gg.......",
                                ".......gg...gg......",
                                "......gg...gg.......",
                                "....................",
                                "...kkkkkkkkkkkk.....",
                                "..kbbbbbbbbbbbbk....",
                                "..kwwwwwwwwwwwwkkk..",
                                "..kwwwwwwwwwwwwk.wk.",
                                "..kwwggggwwwwwwk.wk.",
                                "..kwwggggwwwwwwk.wk.",
                                "..kwwwwwwwwwwwwk.wk.",
                                "..kwwwwwwwwwwwwkkk..",
                                "..kwwwwwwwwwwwwk....",
                                "..kwwwwwwwwwwwwk....",
                                "...kwwwwwwwwwwk.....",
                                "....kkkkkkkkkk......",
                            ],
                            20,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propGamepad",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("d", "propDark"),
                    ("g", "propGray"),
                    ("w", "propWhite"),
                    ("r", "propRed"),
                    ("c", "propCyan"),
                    ("y", "propGold"),
                    ("e", "propGreen"),
                ],
                [18, 9],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "......kkkkkkkkkkkkkkkkkkkkkkkk......",
                                "....kkddddddddddddddddddddddddkk....",
                                "...kddddddddddddddddddddddddddddk...",
                                "..kddddwwddddddddddddddddyyddddddk..",
                                "..kddwwwwwwddddggddggddccddrrddddk..",
                                "..kddddwwddddddddddddddddggddddddk..",
                                "..kddddddddddddddddddddddddddddddk..",
                                ".kddddddddddddddddddddddddddddddddk.",
                                ".kddddddddddddddddddddddddddddddddk.",
                                ".kddddddddddkkkkkkkkkkkkddddddddddk.",
                                ".kddddddddd.k..........k.dddddddddk.",
                                "..kddddddd.k............k.dddddddk..",
                                "...kkkkkkk................kkkkkkk...",
                            ],
                            36,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "......kkkkkkkkkkkkkkkkkkkkkkkk......",
                                "....kkddddddddddddddddddddddddkk....",
                                "...kddddddddddddddddddddddddddddk...",
                                "..kddddggddddddddddddddddwwddddddk..",
                                "..kddggggggddddwwddggddccddwwddddk..",
                                "..kddddggddddddddddddddddeeddddddk..",
                                "..kddddddddddddddddddddddddddddddk..",
                                ".kddddddddddddddddddddddddddddddddk.",
                                ".kddddddddddddddddddddddddddddddddk.",
                                ".kddddddddddkkkkkkkkkkkkddddddddddk.",
                                ".kddddddddd.k..........k.dddddddddk.",
                                "..kddddddd.k............k.dddddddk..",
                                "...kkkkkkk................kkkkkkk...",
                            ],
                            36,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propBook",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("b", "propBook"),
                    ("d", "propBookDk"),
                    ("w", "propWhite"),
                    ("p", "propPaper"),
                    ("g", "propGray"),
                ],
                [20, 8],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "....kkkkkkkkkkkkkk..kkkkkkkkkkkkkk......",
                                "...kwwwwwwwwwwwwwwkkwwwwwwwwwwwwwwk.....",
                                "..kwwgggggwwwwwwwwkkwwwwgggggwwwwwwk....",
                                "..kwwwwwwwwwwwwwwwkkwwwwwwwwwwwwwwwk....",
                                "..kwwgggggggwwwwwwkkwwwwgggggggwwwwk....",
                                "..kwwwwwwwwwwwwwwwkkwwwwwwwwwwwwwwwk....",
                                "..kwwgggggwwwwwwwwkkwwwwgggggwwwwwwk....",
                                "..kpppppppppppppppkkpppppppppppppppk....",
                                ".kbbbbbbbbbbbbbbbbkkbbbbbbbbbbbbbbbbk...",
                                ".kddddddddddddddddkkddddddddddddddddk...",
                                "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk....",
                            ],
                            40,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "....kkkkkkkkkkkkkk..kkkkkkkkkkkkkk......",
                                "...kwwwwwwwwwwwwwwkkwwwwwwwwwwwwwwk.....",
                                "..kwwgggggwwwwwwwwkkwwwwgggggwwwwwwk....",
                                "..kwwwwwwwwwwwwwwwkkwwwwwwwwwwwwwwwk....",
                                "..kwwgggggggwwwwwwkkwwwwgggggggwwwwk....",
                                "..kwwwwwwwwwwwwwwwkkwwwwwwwwwwwwpppk....",
                                "..kwwgggggwwwwwwwwkkwwwwgggggwwpwwwk....",
                                "..kpppppppppppppppkkpppppppppppkpppk....",
                                ".kbbbbbbbbbbbbbbbbkkbbbbbbbbbbbbbbbbk...",
                                ".kddddddddddddddddkkddddddddddddddddk...",
                                "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk....",
                            ],
                            40,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propChat",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("w", "propWhite"),
                    ("c", "propKeyHi"),
                    ("d", "propDark"),
                ],
                [11, 8],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "...kkkkkkkkkkkkkkkk...",
                                "..kcccccccccccccccck..",
                                ".kcccccccccccccccccck.",
                                ".kcccccccccccccccccck.",
                                ".kcccwwcccwwcccddccck.",
                                ".kcccwwcccwwcccddccck.",
                                ".kcccccccccccccccccck.",
                                ".kcccccccccccccccccck.",
                                "..kcccccccccccccccck..",
                                "...kkkkkkcckkkkkkkk...",
                                "........kcck..........",
                                ".......kcck...........",
                                ".......kkk............",
                            ],
                            22,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "...kkkkkkkkkkkkkkkk...",
                                "..kcccccccccccccccck..",
                                ".kcccccccccccccccccck.",
                                ".kcccccccccccccccccck.",
                                ".kcccddcccwwcccwwccck.",
                                ".kcccddcccwwcccwwccck.",
                                ".kcccccccccccccccccck.",
                                ".kcccccccccccccccccck.",
                                "..kcccccccccccccccck..",
                                "...kkkkkkcckkkkkkkk...",
                                "........kcck..........",
                                ".......kcck...........",
                                ".......kkk............",
                            ],
                            22,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propMagnifier",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("c", "propCyan"),
                    ("w", "propWhite"),
                    ("g", "propGold"),
                    ("d", "propGoldDk"),
                    ("h", "propWood"),
                ],
                [11, 11],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                ".....kkkkkkkk.........",
                                "...kkggggggggkk.......",
                                "..kggccccccccggk......",
                                ".kggccwwccccccggk.....",
                                ".kgccwwccccccccgk.....",
                                ".kgccccccccccccgk.....",
                                ".kgccccccccccccgk.....",
                                ".kgccccccccccccgk.....",
                                ".kggccccccccccggk.....",
                                "..kggccccccccggk......",
                                "...kkggggggggggk......",
                                ".....kkkkkkkkdggk.....",
                                ".............khhgk....",
                                "..............khhgk...",
                                "...............khhgk..",
                                "................khhk..",
                                ".................kk...",
                            ],
                            22,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "......kkkkkkkk........",
                                "....kkggggggggkk......",
                                "...kggccccccccggk.....",
                                "..kggccccccwwccggk....",
                                "..kgccccccccwwccgk....",
                                "..kgccccccccccccgk....",
                                "..kgccccccccccccgk....",
                                "..kgccccccccccccgk....",
                                "..kggccccccccccggk....",
                                "...kggccccccccggk.....",
                                "....kkggggggggggk.....",
                                "......kkkkkkkkdggk....",
                                "..............khhgk...",
                                "...............khhgk..",
                                "................khhgk.",
                                ".................khhk.",
                                "..................kk..",
                            ],
                            22,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "accCrown",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("g", "propGold"),
                    ("h", "propGoldHi"),
                    ("d", "propGoldDk"),
                    ("r", "propRed"),
                    ("c", "propCyan"),
                ],
                [19, 19],
                &[(
                    "on",
                    pad_rows(
                        &[
                            ".................kkkk.................",
                            "................khhhhk................",
                            "..kkkk..........kghhgk..........kkkk..",
                            ".khhhhk........kggddggk........khhhhk.",
                            ".kghhgk........kggggggk........kghhgk.",
                            ".kggggkk......kgggrrgggk......kkggggk.",
                            "..kggggkk....kggggrrggggk....kkggggk..",
                            "..kgggggkk..kggggggggggggk..kkgggggk..",
                            "..kggggggkkkkggggggggggggkkkkggggggk..",
                            "...kggggggggggggggggggggggggggggggk...",
                            "...kgggccgggggggggrrgggggggggccgggk...",
                            "...kgggccgggggggggrrgggggggggccgggk...",
                            "...kggggggggggggggggggggggggggggggk...",
                            "...khhhhhhhhhhhhhhhhhhhhhhhhhhhhhhk...",
                            "...kddddddddddddddddddddddddddddddk...",
                            "...kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk...",
                        ],
                        38,
                    ),
                )],
            ),
        );

        m.insert(
            "accNightCap",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("n", "propNight"),
                    ("b", "propNightHi"),
                    ("w", "propWhite"),
                    ("g", "propGoldHi"),
                ],
                [22, 23],
                &[(
                    "on",
                    pad_rows(
                        &[
                            ".................kkkkkkkkkkk....................",
                            "..............kkkbbbbbbbbbbbkkk.................",
                            "...........kkkbbnnnnnnnnnnnnnbbkkk..............",
                            ".........kkbbnnnnnnnggnnnnnnnnnnbbkk............",
                            "........kbbnnnnnnnnggggnnnnnnnnnnnbbk...........",
                            ".......kbbnnnnnnnnnnggnnnnnnnnnnnnnbbk....kkkk..",
                            "......kbbnnnnnnnnnnnnnnnnnnnnnnnnnnnbbk..kwwwwk.",
                            ".....kbbnnnnnggnnnnnnnnnnnnnnggnnnnnnbbkkwwwwwwk",
                            ".....kbnnnnnnggnnnnnnnnnnnnnnggnnnnnnnbbkwwwwwwk",
                            "....kbbnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnbbkwwwwk.",
                            "....kbnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnbbkkkk..",
                            "...kbbnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnnbbk....",
                            "...kbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbk....",
                            "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk...",
                            "..kwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwk...",
                            "..kwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwk...",
                            "..kwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwk...",
                            "...kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk....",
                        ],
                        48,
                    ),
                )],
            ),
        );

        m.insert(
            "accHalo",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("g", "propGold"),
                    ("h", "propGoldHi"),
                    ("w", "propWhite"),
                ],
                [22, 12],
                &[(
                    "on",
                    pad_rows(
                        &[
                            "..........kkkkkkkkkkkkkkkkkkkkkkkk..........",
                            "......kkkkhhhhhhhhhhhhhhhhhhhhhhhhkkkk......",
                            "....kkhhwwwwwwwwwwwwwwwwwwwwwwwwwwwwhhkk....",
                            "...khhwwggggggggggggggggggggggggggggwwhhk...",
                            "..khhgkkkkkkkggggggggggggggggggkkkkkkghhk...",
                            "..kggk.......kkkkkkkkkkkkkkkkkk.......kggk..",
                            "..khhgkkkkkkkggggggggggggggggggkkkkkkghhk...",
                            "...khhgggggggggggggggggggggggggggggggghhk...",
                            "....kkggggggggggggggggggggggggggggggggkk....",
                            "......kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk......",
                        ],
                        44,
                    ),
                )],
            ),
        );

        m.insert(
            "accTopHat",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("d", "propDark"),
                    ("g", "propGray"),
                    ("r", "propRed"),
                    ("y", "propGold"),
                ],
                [23, 25],
                &[(
                    "on",
                    pad_rows(
                        &[
                            "...........kkkkkkkkkkkkkkkkkkkkkkkk...........",
                            "..........kddddddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........kddggddddddddddddddddddddk..........",
                            "..........krrrrrrrrryyyyrrrrrrrrrrrk..........",
                            "..........krrrrrrrrryyyyrrrrrrrrrrrk..........",
                            "..........krrrrrrrrryyyyrrrrrrrrrrrk..........",
                            "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk..",
                            ".kddddddddddddddddddddddddddddddddddddddddddk.",
                            ".kddddddddddddddddddddddddddddddddddddddddddk.",
                            "..kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk..",
                        ],
                        46,
                    ),
                )],
            ),
        );

        m.insert(
            "accGoldHeadphones",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("g", "propGold"),
                    ("h", "propGoldHi"),
                    ("d", "propGoldDk"),
                ],
                [59, 24],
                &[(
                    "on",
                    pad_rows(
                        &[
                            "...................................kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk...................................",
                            ".............................kkkkkkhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhkkkkkk.............................",
                            ".........................kkkkhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhhkkkk.........................",
                            "......................kkkhhgggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggghhkkk......................",
                            "...................kkkhhgggddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddggghhkkk.....................",
                            ".................kkhhgggddkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkddggghhkk...................",
                            "...............kkhhggddkkk................................................................kkkddgghhkk.................",
                            "..............khhggddkk......................................................................kkddgghhk................",
                            ".............khhggddk..........................................................................kddgghhk...............",
                            "............khhggddk............................................................................kddgghhk..............",
                            "...........khhggddk..............................................................................kddgghhk.............",
                            "..........khhggddk................................................................................kddgghhk............",
                            ".........khhggddk..................................................................................kddgghhk...........",
                            "........khhggddk....................................................................................kddgghhk..........",
                            "........khhggdk......................................................................................kdgghhk..........",
                            ".......khhggdk........................................................................................kdgghhk.........",
                            ".......khhggdk........................................................................................kdgghhk.........",
                            "......khhggddk........................................................................................kddgghhk........",
                            ".....kkhhggddk........................................................................................kddgghhkk.......",
                            "....khhhhggddk........................................................................................kddgghhhhk......",
                            "....khhhhggddk........................................................................................kddgghhhhk......",
                            "....khhggggddk........................................................................................kddgggghhk......",
                            "....khhggggddk........................................................................................kddgggghhk......",
                            "....khhggggddk........................................................................................kddgggghhk......",
                            "....khhggggddk........................................................................................kddgggghhk......",
                            ".....kkggggddk........................................................................................kddggggkk.......",
                            ".......kkkkkkk........................................................................................kkkkkkk.........",
                        ],
                        118,
                    ),
                )],
            ),
        );

        m.insert(
            "propButterfly",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("c", "propCyan"),
                    ("g", "propGold"),
                    ("h", "propGoldHi"),
                    ("w", "propWhite"),
                    ("p", "pink"),
                ],
                [9, 7],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "..kkkk......kkkk..",
                                ".kcccck....kcccck.",
                                "kcwcccpk..kpcccwck",
                                "kccccppk..kppcccck",
                                "kccggppkkkkppggcck",
                                ".kggghhkkkkhhgggk.",
                                "..kkkkk.kk.kkkkk..",
                                "..kppkk.kk.kkppk..",
                                ".kppggk.kk.kggppk.",
                                ".kpgggk.kk.kgggpk.",
                                "..kppk..kk..kppk..",
                                "...kk........kk...",
                            ],
                            18,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "..................",
                                ".....kk....kk.....",
                                "....kcck..kcck....",
                                "...kcwck..kcwck...",
                                "...kcppkkkkppck...",
                                "...kggpkkkkpggk...",
                                "....kghkkkkhgk....",
                                "....kppk..kppk....",
                                "....kpgk..kgpk....",
                                ".....kk....kk.....",
                                "..................",
                                "..................",
                            ],
                            18,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propWavePaw",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("p", "main"),
                    ("h", "light"),
                    ("w", "propWhite"),
                ],
                [9, 18],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "....kkkk..........",
                                "...khhppk.........",
                                "..khhpppk.kkk.....",
                                "..kpppppk.kppk....",
                                "...kppppkkkppk....",
                                "...khhpppppppk....",
                                "....khhppppppk....",
                                "....kppppppppk....",
                                ".....kpppppppk....",
                                ".....kppppppk.....",
                                "......kpppppk.....",
                                "......kppppk......",
                                ".......kpppk......",
                                ".......kppk.......",
                                "........kkk.......",
                            ],
                            18,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "......kkkk........",
                                ".....khhppk.......",
                                "....khhppppk......",
                                "....kppppppk......",
                                "....kppppppk......",
                                "...khhppppppk.....",
                                "...khhppppppk.....",
                                "...kppppppppk.....",
                                "....kppppppk......",
                                "....kppppppk......",
                                ".....kppppk.......",
                                ".....kppppk.......",
                                "......kppk........",
                                "......kppk........",
                                "......kkkk........",
                            ],
                            18,
                        ),
                    ),
                    (
                        "c",
                        pad_rows(
                            &[
                                "..........kkkk....",
                                ".........khhppk...",
                                ".....kkk.khhpppk..",
                                "....kppk.kpppppk..",
                                "....kppkkkppppk...",
                                "....kppppppphhk...",
                                "....kppppppphhk...",
                                "....kppppppppk....",
                                "....kpppppppk.....",
                                ".....kppppppk.....",
                                ".....kpppppk......",
                                "......kppppk......",
                                "......kpppk.......",
                                ".......kppk.......",
                                ".......kkk........",
                            ],
                            18,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propSmallPaw",
            make_sprite(
                &[("k", "propInk"), ("p", "main"), ("h", "light")],
                [5, 4],
                &[(
                    "a",
                    pad_rows(
                        &[
                            "..kkkkkk..",
                            ".khhppppk.",
                            "khhppppppk",
                            "kppppppppk",
                            "kppppppppk",
                            ".kppppppk.",
                            "..kkkkkk..",
                        ],
                        10,
                    ),
                )],
            ),
        );

        m.insert(
            "propPillow",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("w", "propWhite"),
                    ("p", "propPaper"),
                    ("b", "propNightHi"),
                    ("n", "propNight"),
                ],
                [46, 6],
                &[(
                    "on",
                    pad_rows(
                        &[
                            "......kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk......",
                            "...kkkwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwkkk...",
                            "..kwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwk..",
                            ".kwwbbbbwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwbbbbwwk.",
                            "kwwbbnnbbwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwbbnnbbwwk",
                            "kwwbbbbwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwwbbbbwwk",
                            "kwwwwwwwwppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppwwwwwwwwwwk",
                            "kwwwwppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppwwwwwwk",
                            ".kwwppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppwwk.",
                            "..kppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppk..",
                            "...kkkppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppppkkk...",
                            "......kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk......",
                        ],
                        92,
                    ),
                )],
            ),
        );

        m.insert(
            "propHandheld",
            make_sprite(
                &[
                    ("k", "propInk"),
                    ("d", "propDark"),
                    ("g", "propGray"),
                    ("w", "propWhite"),
                    ("c", "propCyan"),
                    ("e", "propGreen"),
                    ("r", "propRed"),
                    ("p", "main"),
                    ("h", "light"),
                ],
                [15, 10],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "....kkkkkkkkkkkkkkkkkkkkkk....",
                                "...kggggggggggggggggggggggk...",
                                "...kgkkkkkkkkkkkkkkkkkkkkdk...",
                                "...kgkddddddddddddddddddkdk...",
                                "...kgkddeeeeeeeeeeeeeeddkdk...",
                                "...kgkdddeeecccceeeeedddkdk...",
                                "...kgkddeeeeccwceeeeedddkdk...",
                                "...kgkddeeeeeeeeeeeeeeddkdk...",
                                "...kgkddddddddddddddddddkdk...",
                                "...kgkkkkkkkkkkkkkkkkkkkkdk...",
                                ".kkkkggggggggggggggggggggkkkk.",
                                "khhppkggkkggggggggggggggkppphk",
                                "kppppkgkkkkggggggggggrrgkppppk",
                                "kppppkggkkggggggggrrggggkppppk",
                                ".kkkkggggggggggggggggggggkkkk.",
                                "...kggggggggggggggggggggggk...",
                                "....kkkkkkkkkkkkkkkkkkkkkk....",
                            ],
                            30,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "....kkkkkkkkkkkkkkkkkkkkkk....",
                                "...kggggggggggggggggggggggk...",
                                "...kgkkkkkkkkkkkkkkkkkkkkdk...",
                                "...kgkddddddddddddddddddkdk...",
                                "...kgkddeeeeeeeeeeeeeeddkdk...",
                                "...kgkddeeeeeeeecccceeddkdk...",
                                "...kgkddeeeeeeeeccwceeddkdk...",
                                "...kgkddeeeeeeeeeeeeeeddkdk...",
                                "...kgkddddddddddddddddddkdk...",
                                "...kgkkkkkkkkkkkkkkkkkkkkdk...",
                                ".kkkkggggggggggggggggggggkkkk.",
                                "kppppkggkkggggggggggggggkppphk",
                                "khhppkgkkkkggggggggggrrgkppppk",
                                "kppppkggkkggggggggrrggggkhhppk",
                                ".kkkkggggggggggggggggggggkkkk.",
                                "...kggggggggggggggggggggggk...",
                                "....kkkkkkkkkkkkkkkkkkkkkk....",
                            ],
                            30,
                        ),
                    ),
                ],
            ),
        );

        m.insert(
            "propDustPuff",
            make_sprite(
                &[("w", "propWhite"), ("g", "propPaper")],
                [5, 3],
                &[
                    (
                        "a",
                        pad_rows(
                            &[
                                "...wwww...",
                                ".wwwwwwww.",
                                "wwwwggwwww",
                                ".ggwwwwgg.",
                                "...gggg...",
                            ],
                            10,
                        ),
                    ),
                    (
                        "b",
                        pad_rows(
                            &[
                                "....ww....",
                                "..ww..ww..",
                                ".gg....gg.",
                                "..........",
                                "..........",
                            ],
                            10,
                        ),
                    ),
                ],
            ),
        );

        m
    });
