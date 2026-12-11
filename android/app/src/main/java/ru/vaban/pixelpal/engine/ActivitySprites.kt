package ru.vaban.pixelpal.engine

data class RawSpriteDef(
    val keys: Map<String, String> = emptyMap(),
    val anchor: IntArray? = null,
    val frames: Map<String, List<String>>? = null,
    val mirror: String? = null,
)

object ActivitySprites {
    val PROP_COLORS: Map<String, String> = mapOf(
        "propInk" to "#111827",
        "propWhite" to "#f8fafc",
        "propGray" to "#94a3b8",
        "propDark" to "#334155",
        "propKeyHi" to "#38bdf8",
        "propRed" to "#ef4444",
        "propCyan" to "#22d3ee",
        "propGold" to "#fbbf24",
        "propCream" to "#fef3c7",
        "propWood" to "#a16207",
        "propWoodHi" to "#ca8a04",
        "propStraw" to "#eab308",
        "propStrawDk" to "#a16207",
        "propGreen" to "#4ade80",
        "propCoffee" to "#78350f",
        "propPaper" to "#e2e8f0",
        "propBook" to "#3b82f6",
        "propBookDk" to "#1d4ed8",
        "propGoldHi" to "#fde68a",
        "propGoldDk" to "#b45309",
        "propNight" to "#1e3a8a",
        "propNightHi" to "#3b82f6",
    )

    private fun padRows(rows: List<String>, width: Int): List<String> =
        rows.map { r ->
            if (r.length >= width) r.substring(0, width)
            else r + ".".repeat(width - r.length)
        }

    private fun makeSprite(
        keys: Map<String, String>,
        ax: Int,
        ay: Int,
        frames: Map<String, List<String>>,
    ) = RawSpriteDef(keys = keys, anchor = intArrayOf(ax, ay), frames = frames)

    val DEFAULT_PROPS: Map<String, RawSpriteDef> by lazy {
        val m = LinkedHashMap<String, RawSpriteDef>()

        m["propCoffee"] = makeSprite(
            mapOf("k" to "propInk", "w" to "propWhite", "g" to "propGray", "b" to "propCoffee"),
            10, 14,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 20
                ),
                "b" to padRows(
                    listOf(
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
                    ), 20
                ),
            ),
        )

        m["propBook"] = makeSprite(
            mapOf("k" to "propInk", "b" to "propBook", "d" to "propBookDk", "w" to "propWhite", "p" to "propPaper", "g" to "propGray"),
            20, 8,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 40
                ),
                "b" to padRows(
                    listOf(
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
                    ), 40
                ),
            ),
        )

        m["propChat"] = makeSprite(
            mapOf("k" to "propInk", "w" to "propWhite", "c" to "propKeyHi", "d" to "propDark"),
            11, 8,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 22
                ),
                "b" to padRows(
                    listOf(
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
                    ), 22
                ),
            ),
        )

        m["accCrown"] = makeSprite(
            mapOf("k" to "propInk", "g" to "propGold", "h" to "propGoldHi", "d" to "propGoldDk", "r" to "propRed", "c" to "propCyan"),
            19, 19,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 38
                )
            ),
        )

        m["accNightCap"] = makeSprite(
            mapOf("k" to "propInk", "n" to "propNight", "b" to "propNightHi", "w" to "propWhite", "g" to "propGoldHi"),
            22, 23,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 48
                )
            ),
        )

        m["accHalo"] = makeSprite(
            mapOf("k" to "propInk", "g" to "propGold", "h" to "propGoldHi", "w" to "propWhite"),
            22, 12,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 44
                )
            ),
        )

        m["accTopHat"] = makeSprite(
            mapOf("k" to "propInk", "d" to "propDark", "g" to "propGray", "r" to "propRed", "y" to "propGold"),
            23, 25,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 46
                )
            ),
        )

        m["accGoldHeadphones"] = makeSprite(
            mapOf("k" to "propInk", "g" to "propGold", "h" to "propGoldHi", "d" to "propGoldDk"),
            59, 24,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 118
                )
            ),
        )

        m["propButterfly"] = makeSprite(
            mapOf("k" to "propInk", "c" to "propCyan", "g" to "propGold", "h" to "propGoldHi", "w" to "propWhite", "p" to "pink"),
            9, 7,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 18
                ),
                "b" to padRows(
                    listOf(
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
                    ), 18
                ),
            ),
        )

        m["propWavePaw"] = makeSprite(
            mapOf("k" to "propInk", "p" to "main", "h" to "light", "w" to "propWhite"),
            9, 18,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 18
                ),
                "b" to padRows(
                    listOf(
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
                    ), 18
                ),
                "c" to padRows(
                    listOf(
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
                    ), 18
                ),
            ),
        )

        m["propSmallPaw"] = makeSprite(
            mapOf("k" to "propInk", "p" to "main", "h" to "light"),
            5, 4,
            mapOf(
                "a" to padRows(
                    listOf(
                        "..kkkkkk..",
                        ".khhppppk.",
                        "khhppppppk",
                        "kppppppppk",
                        "kppppppppk",
                        ".kppppppk.",
                        "..kkkkkk..",
                    ), 10
                )
            ),
        )

        m["propPillow"] = makeSprite(
            mapOf("k" to "propInk", "w" to "propWhite", "p" to "propPaper", "b" to "propNightHi", "n" to "propNight"),
            46, 6,
            mapOf(
                "on" to padRows(
                    listOf(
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
                    ), 92
                )
            ),
        )

        m["propHandheld"] = makeSprite(
            mapOf(
                "k" to "propInk", "d" to "propDark", "g" to "propGray", "w" to "propWhite",
                "c" to "propCyan", "e" to "propGreen", "r" to "propRed", "p" to "main", "h" to "light",
            ),
            15, 10,
            mapOf(
                "a" to padRows(
                    listOf(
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
                    ), 30
                ),
                "b" to padRows(
                    listOf(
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
                    ), 30
                ),
            ),
        )

        m["propDustPuff"] = makeSprite(
            mapOf("w" to "propWhite", "g" to "propPaper"),
            5, 3,
            mapOf(
                "a" to padRows(
                    listOf(
                        "...wwww...",
                        ".wwwwwwww.",
                        "wwwwggwwww",
                        ".ggwwwwgg.",
                        "...gggg...",
                    ), 10
                ),
                "b" to padRows(
                    listOf(
                        "....ww....",
                        "..ww..ww..",
                        ".gg....gg.",
                        "..........",
                        "..........",
                    ), 10
                ),
            ),
        )

        m
    }
}
