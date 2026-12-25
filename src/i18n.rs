pub(crate) mod settings;
pub(crate) mod files;

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static RNG_STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);

pub fn rand_u64() -> u64 {
    let mut s = RNG_STATE.load(Ordering::Relaxed);
    if s == 0x9E37_79B9_7F4A_7C15 {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(123456789);
        s ^= seed.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    }
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    RNG_STATE.store(s, Ordering::Relaxed);
    s
}

pub fn rand_f32() -> f32 {
    ((rand_u64() >> 40) as f32) / ((1u32 << 24) as f32)
}

pub fn pick<'a>(list: &'a [&'a str]) -> &'a str {
    if list.is_empty() {
        return "";
    }
    let idx = (rand_u64() as usize) % list.len();
    list[idx]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn from_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::Ru
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }
}

pub fn tr(lang: Lang, ru: &'static str, en: &'static str) -> &'static str {
    match lang {
        Lang::Ru => ru,
        Lang::En => en,
    }
}

pub fn pick_lang(lang: Lang, ru: &'static [&'static str], en: &'static [&'static str]) -> &'static str {
    match lang {
        Lang::Ru => pick(ru),
        Lang::En => pick(en),
    }
}

pub fn break_soft_phrase(lang: Lang, mins: u32) -> String {
    let ru = [
        format!("Уже {mins} мин за компом. Встань, потянись — кресло без тебя не убежит."),
        format!("Прошло {mins} мин. Поздравляю, ты почти сросся со стулом! Пора встать."),
        format!("{mins} мин без паузы. Глаза просят пощады, а спина пишет заявление об увольнении."),
        format!("Прошло {mins} мин! Сходи попей воды, проверь, существует ли ещё реальный мир."),
        format!("{mins} мин сидишь как статуя. Разомнись, пока тебя в музей не сдали!"),
        format!("Твои {mins} мин вышли. Код никуда не денется, а вот позвоночник — вопрос спорный."),
        format!("Ого, {mins} мин подряд! Даже я успел походить, а ты всё в монитор смотришь."),
        format!("{mins} мин — солидно. Теперь героически оторвись от экрана на пару минут!"),
        format!("Прошло {mins} мин. Встань, разомни плечи — сделай вид, что ты живой человек."),
        format!("{mins} мин! Твоя осанка сейчас напоминает креветку. Вставай потянуться!"),
        format!("Пролетело {mins} мин. Дай глазам посмотреть на что-то дальше 50 сантиметров."),
        format!("{mins} мин за экраном — пора на техперерыв! Чай сам себя не нальёт."),
    ];
    let en = [
        format!("{mins} min at the screen. Stand up and stretch — your chair won't run away."),
        format!("{mins} min passed. Congrats, you're 90% fused with your chair! Time to stand up."),
        format!("{mins} min non-stop. Your eyes beg for mercy and your back is typing a resignation letter."),
        format!("{mins} min already! Go grab some water and confirm the outside world still exists."),
        format!("{mins} min sitting like a statue. Move around before a museum claims you!"),
        format!("That's {mins} min. Your tasks will wait, your spine might not."),
        format!("{mins} min straight! Even I went for a pixel stroll while you stared at the monitor."),
        format!("{mins} min — impressive. Now heroically detach from the screen for 2 minutes!"),
        format!("{mins} min! Your posture currently resembles a shrimp. Stand up and stretch!"),
        format!("{mins} min flew by. Look at something farther than 20 inches away!"),
        format!("{mins} min of screen time — pit stop! Tea isn't going to pour itself."),
    ];
    match lang {
        Lang::Ru => ru[(rand_u64() as usize) % ru.len()].clone(),
        Lang::En => en[(rand_u64() as usize) % en.len()].clone(),
    }
}

pub const BREAK_ESCALATED_RU: &[&str] = &[
    "Ты сидишь уже слишком долго! Встань хотя бы на пару минут — спина скажет спасибо.",
    "Алло, человек! Спина уже знаком вопроса согнулась. Пора встать!",
    "Я не отстану, пока ты не пройдёшься. Хотя бы до кухни!",
    "Глаза не казённые, вставай давай! Пара минут погоды не сделает.",
    "Игнорить меня вздумал? Твой позвоночник этого не простит — марш разминаться!",
    "Серьёзно, всё ещё сидишь?! Я сейчас начну прыгать громче!",
    "Ты пустил корни в это кресло. Срочная эвакуация на 2 минуты!",
    "Думаешь, если не смотреть на меня, перерыв отменится? Нет! Вставай!",
    "Остеохондроз уже стучится в чат. Встань и потянись немедленно!",
    "Я терпеливый пиксель, но даже у меня нервы сдают. Иди разомнись!",
    "Кнопка «Перерыв» не для красоты тут висит — сходи реально отдохни!",
    "Ещё минута такого сидения, и мы с твоей спиной объявим забастовку!",
    "Вставай, герой клавиатуры! Монитор без тебя не заскучает.",
    "Напоминаю настойчиво: люди не созданы для 100% аптайма на стуле!",
];

pub const BREAK_ESCALATED_EN: &[&str] = &[
    "You've been sitting way too long! Stand up for a couple minutes — your back will thank you.",
    "Hey human! Your posture looks like a shrimp right now. Stand up!",
    "I'm not stopping until you stretch. At least walk to the kitchen!",
    "Rest those eyes for two minutes — your tasks won't run away.",
    "Ignoring me, huh? Your spine will remember this betrayal — go stretch!",
    "Seriously, STILL sitting?! Don't make me jump louder!",
    "You've literally grown roots into that chair. Emergency 2-minute evacuation!",
    "Pretending I'm not here won't cancel break time. Up you go!",
    "Back pain has entered the chat. Stand up and stretch right now!",
    "I'm a patient little pixel, but even I have limits. Go walk around!",
    "That 'Break' button isn't just decoration — go actually rest!",
    "One more minute of slouching and your spine and I are going on strike!",
    "Stand up, keyboard warrior! Your monitor can survive two minutes alone.",
    "Friendly reminder: humans aren't built for 100% chair uptime!",
];

pub const RETURN_RU: &[&str] = &[
    "Ну наконец-то размялся!",
    "О, живой вернулся! Глаза сказали спасибо.",
    "Засчитано! Перерыв пошёл на пользу, погнали дальше.",
    "С возвращением! Я тут без тебя уже кофе попил.",
    "Воот, молодец. Можно снова творить.",
    "О, явился! Надеюсь, хоть воды попил.",
];
pub const RETURN_EN: &[&str] = &[
    "Finally took a break!",
    "Look who's back! Your eyes thank you.",
    "Nice! Break counted — ready to roll again.",
    "Welcome back! I had a quick pixel coffee while you were gone.",
    "Good job stretching. Back to it!",
    "You survived stepping away! Hope you drank some water.",
];

pub fn format_away_countdown(rem_sec: u64, lang: Lang) -> String {
    match lang {
        Lang::Ru => format!("Отсчёт отдыха через {rem_sec} сек… Заканчивай дела и отходи от ПК."),
        Lang::En => format!("Break tracking starts in {rem_sec}s… Wrap up and step away."),
    }
}

pub fn format_rest_timer(lang: Lang, clock: &str) -> String {
    format!("{} {clock}", tr(lang, "Отдых:", "Rest:"))
}

pub fn format_short_sec(sec: u64, lang: Lang) -> String {
    if sec < 60 {
        match lang {
            Lang::Ru => format!("{sec} сек"),
            Lang::En => format!("{sec}s"),
        }
    } else {
        let m = sec / 60;
        let s = sec % 60;
        match lang {
            Lang::Ru => {
                if s == 0 {
                    format!("{m} мин")
                } else {
                    format!("{m} мин {s} сек")
                }
            }
            Lang::En => {
                if s == 0 {
                    format!("{m}m")
                } else {
                    format!("{m}m {s}s")
                }
            }
        }
    }
}

pub fn format_away_short(elapsed_sec: u64, min_min: u32, lang: Lang) -> String {
    let dur = format_short_sec(elapsed_sec, lang);
    let ru = [
        format!("Всего {dur}?! Это не перерыв — нужно хотя бы {min_min} мин. Таймер не сбрасываю!"),
        format!("Эй, {dur} — даже чайник не успел закипеть! Минимум {min_min} мин, без халтуры."),
        format!("Уже обратно через {dur}? Не засчитано — встань нормально хотя бы на {min_min} мин!"),
        format!("Ха, {dur} — и типа отдохнул? Нужно от {min_min} мин, продолжаю считать работу!"),
    ];
    let en = [
        format!("Only {dur}?! That's not a break — need at least {min_min} min. Timer stays!"),
        format!("Hey, {dur} wasn't even long enough to stretch! Need {min_min} min minimum."),
        format!("Back after {dur}? Doesn't count — step away for at least {min_min} min!"),
        format!("Nice try, {dur} doesn't fool me. Rest at least {min_min} min to reset!"),
    ];
    match lang {
        Lang::Ru => ru[(rand_u64() as usize) % ru.len()].clone(),
        Lang::En => en[(rand_u64() as usize) % en.len()].clone(),
    }
}

pub fn format_away_done(elapsed_sec: u64, lang: Lang) -> String {
    let dur = format_short_sec(elapsed_sec, lang);
    let ru = [
        format!("Отдохнул {dur} — засчитано! Таймер перерыва сброшен."),
        format!("С возвращением! {dur} без экрана — то что надо, таймер обнулил."),
        format!("Красава, {dur} честного перерыва! Счётчик работы пошёл с нуля."),
    ];
    let en = [
        format!("Rested for {dur} — counted! Break timer reset."),
        format!("Welcome back! {dur} away from the screen — timer restarted."),
        format!("Nice! {dur} of real break time — work timer back to zero."),
    ];
    match lang {
        Lang::Ru => ru[(rand_u64() as usize) % ru.len()].clone(),
        Lang::En => en[(rand_u64() as usize) % en.len()].clone(),
    }
}

pub fn format_idle_short_grumble(idle_sec: u64, limit_min: u32, lang: Lang) -> String {
    let dur = format_short_sec(idle_sec, lang);
    let ru = [
        format!("Ты отошёл всего на {dur} — маловато! Чтобы сбросить таймер, отдохни хотя бы {limit_min} мин."),
        format!("{dur} простоя — и уже за комп? Не-а, для нормального перерыва нужно {limit_min} мин!"),
        format!("Слишком быстрый перерыв ({dur})! Дай глазам хотя бы {limit_min} мин."),
    ];
    let en = [
        format!("You only stepped away for {dur} — need at least {limit_min} min to reset!"),
        format!("Back after {dur} idle? Nope, take at least {limit_min} min to really rest!"),
        format!("Too short ({dur})! Give your eyes at least {limit_min} min."),
    ];
    match lang {
        Lang::Ru => ru[(rand_u64() as usize) % ru.len()].clone(),
        Lang::En => en[(rand_u64() as usize) % en.len()].clone(),
    }
}

pub const SNOOZE_RU: &[&str] = &[
    "Хорошо, напомню через 10 минут!",
    "Классическое «ещё 10 минуточек»... Ладно, записал.",
    "Ладно, +10 минут. Но потом без отмазок!",
    "Ну-ну, верю. Через 10 минут снова постучу.",
];
pub const SNOOZE_EN: &[&str] = &[
    "Fine, I'll remind you in 10 minutes.",
    "Ah yes, the classic 'just 10 more minutes'... Noted.",
    "Okay, +10 min. No excuses next time!",
    "Sure, sure. I'll knock again in 10 minutes.",
];

pub const POKE_RU: &[&str] = &[
    "Руки убери, я занят.",
    "Чё тыкаешь? Я тебе не кнопка.",
    "О, опять кликать начал. Работать не пробовал?",
    "Да-да, очень смешно. Ещё раз ткнёшь — обижусь.",
    "Хватит меня трогать, пиксели сотрёшь.",
    "Серьёзно? Из всех окон ты решил потыкать в меня?",
    "Отстань, я тут вообще-то занят делом.",
    "Осторожнее, терпение у меня не бесконечное.",
    "Ты меня проверяешь на прочность или просто скучаешь?",
    "Ладно, потыкал — и хватит. Иди работай.",
    "Меня не нажимать надо, а задачи закрывать.",
    "Ай! Предупреждать надо.",
    "Я не антистресс-игрушка... ну ладно, чуть-чуть.",
    "Мышкой не тычь, я не сенсорный экран.",
    "Эй! У меня тут личное пространство, между прочим.",
    "За каждый тык я записываю тебе +1 минуту к перерыву.",
    "Ты думаешь, если на меня нажать, баг сам починится?",
    "У меня вообще-то лапки, я сдачи дать не могу. Нечестно!",
    "Ну всё-всё, заметил тебя. Что хотел?",
];
pub const POKE_EN: &[&str] = &[
    "Hands off, I'm busy.",
    "Stop poking me. I'm not a button.",
    "Oh, clicking me again? Ever tried working?",
    "Yeah, hilarious. One more click and I'm ignoring you.",
    "Quit it, you're going to rub my pixels off.",
    "Seriously? Out of all your windows, you clicked me?",
    "Leave me alone, I'm supervising here.",
    "Careful, my patience isn't infinite.",
    "Are you stress-testing me or just procrastinating?",
    "Okay, you poked me. Now get back to work.",
    "Ow! Give me a heads-up next time.",
    "I'm not a fidget toy... okay, maybe a little.",
    "Don't poke — I'm not a touchscreen.",
    "Hey! Personal space, please!",
    "Every poke adds +1 minute to your next break lecture.",
    "Clicking me won't magically fix that bug, you know.",
    "Alright, alright, you have my attention. What's up?",
];

pub const POKE_SPAM_RU: &[&str] = &[
    "ДА ХВАТИТ УЖЕ! Я щас твой курсор укушу!",
    "Ты серьёзно меня кликером решил затыкать?!",
    "Всё, я в домике. Нажимай сколько хочешь.",
    "Прекрати! У меня сейчас пиксели осыпятся!",
    "Эй, кликер-чемпион, пощади!",
    #[cfg(not(target_os = "macos"))]
    "Ещё один клик — и я спрячусь за панель задач!",
    #[cfg(target_os = "macos")]
    "Ещё один клик — и я спрячусь за Dock!",
];
pub const POKE_SPAM_EN: &[&str] = &[
    "OKAY STOP! I'm about to bite your cursor!",
    "Are you speedrunning annoying your desktop pet?!",
    "That's it, I'm ignoring you now.",
    "Stop! You're gonna shake my pixels loose!",
    "Easy there, clicker champion!",
    #[cfg(not(target_os = "macos"))]
    "One more click and I'm hiding behind the taskbar!",
    #[cfg(target_os = "macos")]
    "One more click and I'm hiding behind the Dock!",
];

pub const POKE_WARN_RU: &[&str] = &[
    "Ещё пару раз тыкнешь — я за себя не ручаюсь!",
    "Последнее китайское предупреждение! Убери курсор!",
    "Считаю до трёх... Ты реально испытываешь моё терпение!",
    "Хватит!! Я сейчас запущу протокол возмездия!",
];
pub const POKE_WARN_EN: &[&str] = &[
    "Poke me a couple more times and I won't be responsible for what happens!",
    "Final warning! Step away from the mouse button!",
    "Counting to three... You're really testing my patience!",
    "Stop!! Initiating retaliation protocol soon!",
];

pub const PET_RU: &[&str] = &[
    "Ооо, вот тут хорошо... продолжай.",
    "Ладно, это засчитано. Ты сегодня молодец.",
    "Мурр... если так гладить, я вообще работать перестану.",
    "Осторожно, могу привыкнуть к такому сервису.",
    "Хи-хи, щекотно же!",
    "Вот это я понимаю — правильное обращение с питомцем.",
];
pub const PET_EN: &[&str] = &[
    "Ooooh, right there... keep going.",
    "Okay, you're officially my favorite human today.",
    "Purr... keep petting me and nothing is getting done.",
    "Careful, I might get used to this VIP treatment.",
    "Hehe, that tickles!",
    "Now THAT is proper companion care.",
];

pub const FORGIVE_RU: &[&str] = &[
    "Ладно-ладно, прощаю. Но больше так не тыкай!",
    "Хмф... ну хорошо, подкупил. Приятно.",
    "Вот так бы сразу! А то тыкать начал...",
    "Окей, мир. Но я всё равно припомню.",
];
pub const FORGIVE_EN: &[&str] = &[
    "Alright, alright, forgiven. Just no more poking!",
    "Hmph... okay, fine, that actually feels nice.",
    "See? Was petting me that hard?",
    "Truce. Still keeping an eye on you though.",
];

pub const DRAG_RU: &[&str] = &[
    "Ой, переезжаем? Тут вид вроде получше!",
    "Только аккуратнее, меня укачивает!",
    "О, новое местечко! Здесь и обоснуюсь.",
    "Эй, без резких манёвров! Я не пристёгнут.",
    "Ура, смена обстановки! На том углу уже скучно было.",
    "Посадка мягкая? Ну, сойдёт.",
];
pub const DRAG_EN: &[&str] = &[
    "Moving house? Better view over here!",
    "Easy on the turns, I get motion sick!",
    "Ooh, new spot! I'll settle right here.",
    "Hey, no sudden maneuvers! I don't have a seatbelt.",
    "Nice, a change of scenery!",
    "Smooth landing? Eh, good enough.",
];

pub const DIZZY_RU: &[&str] = &[
    "Ой-ой... меня укачало! Хватит трясти!",
    "Земля кружится... отпусти меня!",
    "Ууу... всё плывёт, сейчас пикселями стошнит!",
    "Эй, я тебе не шейкер! Голова кругом...",
    "Остановите карусель, я сойду!",
];
pub const DIZZY_EN: &[&str] = &[
    "Whoa... I'm dizzy! Stop shaking me!",
    "The room is spinning... put me down!",
    "Ugh... everything's spinning, my pixels feel sick!",
    "Hey, I'm not a cocktail shaker! So dizzy...",
    "Stop the ride, I want to get off!",
];

#[allow(dead_code)]
pub const THROW_RU: &[&str] = &[
    "УИИИИ!! Я тебе не баскетбольный мячик!",
    "Бум-бум! Отскок засчитан, но аккуратнее!",
    "Паркур! Приземлился на все лапы!",
    "Ой-ой, стены жёсткие! Ещё разок — и я обижусь!",
    "Полетели! Жаль, парашют не выдали.",
];
#[allow(dead_code)]
pub const THROW_EN: &[&str] = &[
    "WHEEEE!! Hey, I'm not a basketball!",
    "Boing! Nice bounce, go easy on me though!",
    "Parkour! Landed right on my feet!",
    "Oof, those screen walls are hard!",
    "Flying without a parachute again!",
];

pub const GREET_MORNING_RU: &[&str] = &[
    "Доброе утро! Кофе уже налил?",
    "С добрым утром! Погнали покорять день.",
    "Проснулись, потянулись — я уже на посту!",
];
pub const GREET_MORNING_EN: &[&str] = &[
    "Good morning! Got your coffee yet?",
    "Morning! Ready to conquer the day?",
    "Rise and shine — I'm already on duty!",
];
pub const GREET_DAY_RU: &[&str] = &[
    "Привет! Я тут, присматриваю за порядком.",
    "Салют! Какие планы на сегодня?",
    "О, привет! Готов к продуктивному дню (или к видосикам).",
];
pub const GREET_DAY_EN: &[&str] = &[
    "Hey there! Keeping an eye on things.",
    "Hi! What's the plan for today?",
    "Hello! Ready for productivity (or videos).",
];
pub const GREET_EVENING_RU: &[&str] = &[
    "Добрый вечер! Как прошёл день?",
    "Вечерний сеанс открыт! Только не засиживайся до ночи.",
    "Привет-привет! Уютного вечера за компом.",
];
pub const GREET_EVENING_EN: &[&str] = &[
    "Good evening! How was your day?",
    "Evening session started! Don't stay up too late.",
    "Hey! Wishing you a cozy evening at the PC.",
];
pub const GREET_NIGHT_RU: &[&str] = &[
    "Ого, ночная смена? Я с тобой, но спать тоже надо!",
    "Полуночный привет! Тихо, уютно, только мы и монитор.",
    "Не спится? Ладно, посижу рядом на страже.",
];
pub const GREET_NIGHT_EN: &[&str] = &[
    "Whoa, night shift? I'm here with you, just don't forget sleep!",
    "Midnight hello! Just you, me, and the monitor glow.",
    "Can't sleep? I'll keep you company.",
];

pub const BUDDY_PHRASES_RU: &[&str] = &[
    "Мы с тобой уже сработались, да?",
    "Если что, я на твоей стороне. Даже если код не собирается.",
    "Хорошо сидим! Главное — не забывай иногда размяться.",
    "Приятно делить с тобой один рабочий стол.",
    "Загляни в гардероб — вдруг там уже лежит что-то новенькое.",
];
pub const BUDDY_PHRASES_EN: &[&str] = &[
    "We make a pretty good team by now, don't we?",
    "I'm on your side, even when the build refuses to pass.",
    "Good company! Just don't forget to stretch once in a while.",
    "Always nice sharing a desktop with you.",
    "Check the wardrobe — maybe there's something new to try on.",
];

pub const TRICK_RU: &[&str] = &[
    "Опа — сальто!",
    "Фокус-покус! Я на месте.",
    "Лови жонглирование курсорами! Твой не трогаю, честно.",
];
pub const TRICK_EN: &[&str] = &[
    "Ta-da — backflip!",
    "Now you see me, now you don't!",
    "Cursor juggling! Hands off your real one, I promise.",
];

pub const LEGEND_CELEBRATION_RU: &str = "С праздником! Спасибо, что мы столько времени вместе — ты легенда!";
pub const LEGEND_CELEBRATION_EN: &str = "Happy celebration! Thanks for spending so much time together — you're a legend!";

pub const CLEANING_RU: &[&str] = &[
    "Опять хлам выкинул? Ладно, подмету...",
    "Убираюсь за тобой. Как обычно.",
    "Чистота сама себя не наведёт, да?",
    "Ого, расхламление! Прям дышать легче стало.",
    "Вжух-вжух — и следа не осталось.",
];
pub const CLEANING_EN: &[&str] = &[
    "Tossing junk again? Fine, I'll sweep up...",
    "Cleaning up after you. As usual.",
    "Guess the mess won't sweep itself.",
    "Decluttering! Already feels fresher in here.",
    "Sweep, sweep — spotless again.",
];

pub const VIBECODING_RU: &[&str] = &[
    "О, вайбкодим? Только промпт нормально напиши.",
    "Опять нейросеть за тебя работает? Уважаю.",
    "Харнес открыт — можно попить кофе и посмотреть.",
    "Вайбкодинг пошёл. Главное потом проверить, чё оно нагенерило.",
    "Я тоже своего рода ИИ-агент. Только красивее.",
    "Интересно, с первого раза заведётся или со второго?",
];
pub const VIBECODING_EN: &[&str] = &[
    "Oh, vibecoding? At least write a decent prompt.",
    "Letting the AI do the heavy lifting again? Respect.",
    "Harness is open — time to sip coffee and watch.",
    "Vibecoding mode on. Just remember to actually test it.",
    "I'm kind of an AI agent too. Just way cuter.",
    "Place your bets: compiles on try #1 or try #2?",
];

pub const CODING_RU: &[&str] = &[
    "Очки надеты, кофе налит — погнали кодить!",
    "Так-так, что сегодня чиним или ломаем?",
    "Не забудь коммититься почаще, а то знаю я тебя.",
    "О, редактор открыт. Серьёзный настрой пошёл!",
    "Свежий код! Пахнет новыми фичами (и парой багов).",
];
pub const CODING_EN: &[&str] = &[
    "Glasses on, coffee poured — let's write some code!",
    "So, what are we fixing or breaking today?",
    "Commit often, I know how this goes.",
    "Editor's open — serious focus mode engaged!",
    "Fresh code! Smells like new features (and two tiny bugs).",
];

pub const GAMING_RU: &[&str] = &[
    "Опа, время катки! Тащи давай!",
    "Беру геймпад — буду болеть за тебя.",
    "Только не говори потом «ещё одну и спать».",
    "GL HF! Если проиграешь — я ничего не видел.",
    "Переключаюсь в режим киберспортивного комментатора.",
];
pub const GAMING_EN: &[&str] = &[
    "Game time! Go carry the team!",
    "Grabbing my controller — I'm cheering for you.",
    "Just don't say 'one last match' five times in a row.",
    "GL HF! If you lose, I saw nothing.",
    "Switching into esports commentator mode.",
];

pub const WATCHING_RU: &[&str] = &[
    "Попкорн взял, 3D-очки надел. Что смотрим?",
    "О, киносеанс! Подвинься, мне тоже интересно.",
    "Только не на 3 часа подряд, ладно?",
    "Идеальный момент, чтобы откинуться на спинку стула.",
];
pub const WATCHING_EN: &[&str] = &[
    "Popcorn ready, 3D glasses on. What are we watching?",
    "Movie time! Scoot over, I want to watch too.",
    "Just not a 3-hour rabbit hole, deal?",
    "Perfect excuse to lean back and chill.",
];

pub const MUSIC_RU: &[&str] = &[
    "О, пошла годнота! Надеваю наушники.",
    "С музыкой сразу +50% к настроению!",
    "Качает! Сейчас буду пританцовывать в такт.",
    "Отличный саундтрек для этого дня.",
];
pub const MUSIC_EN: &[&str] = &[
    "Ooh, tunes! Putting my headphones on.",
    "Instant +50% mood buff with music!",
    "Banger! Watch me bounce to the beat.",
    "Solid soundtrack for today.",
];

pub const CHATTING_RU: &[&str] = &[
    "Опять в чатиках? Там хоть что-то интересное?",
    "Отвечай быстрее, а то подумают, что игноришь!",
    "Надеюсь, это не рабочее «есть минутка?».",
    "Я не подглядываю... ну, почти.",
];
pub const CHATTING_EN: &[&str] = &[
    "Back in chat? Anything juicy happening?",
    "Reply fast before they think you're ghosting!",
    "Hope it's not a work 'got a quick minute?' message.",
    "I'm not peeking... well, maybe a tiny bit.",
];

pub const AUDIO_SPIKE_RU: &[&str] = &[
    "Ой! Громко!",
    "ААА! Чуть пиксели не растерял от такого звука!",
    "Воу, потише! Я аж подпрыгнул!",
];
pub const AUDIO_SPIKE_EN: &[&str] = &[
    "Whoa! Loud!",
    "YIKES! Nearly shook my pixels off!",
    "Easy on the volume! Made me jump!",
];

pub const CALL_END_RU: &[&str] = &[
    "Созвон закончился! Признайся, это же можно было решить одним сообщением?",
    "Фух, отстрелялись! Снимаю гарнитуру, выдыхаем.",
    "Звонок завершён. Надеюсь, не накидали ещё пять задач «на вчера»!",
    "Наконец-то тишина! Созвон пережит успешно.",
];
pub const CALL_END_EN: &[&str] = &[
    "Call's over! Be honest — could that have been a single message?",
    "Phew, survived another meeting! Taking the headset off.",
    "Call ended. Hope nobody dropped 5 urgent tasks on you!",
    "Sweet silence at last! Meeting complete.",
];

pub const CLIP_SECRET_RU: &[&str] = &[
    "Я отвернулся! Только не закоммить этот ключ в Git.",
    "Ой, API-ключ! Закрываю глаза, ничего не видел 🔒",
    "Секретный ключ в буфере — береги его от публичных репо!",
];
pub const CLIP_SECRET_EN: &[&str] = &[
    "Looking away! Don't accidentally commit that key to Git.",
    "Whoa, an API key! Eyes closed, I saw nothing 🔒",
    "Secret key copied — keep it out of public repos!",
];

pub const CLIP_ERROR_RU: &[&str] = &[
    "Опять красный текст... Ничего, сейчас раскопаем и пофиксим!",
    "Классический стектрейс! Идёшь спрашивать у ИИ или сам добьёшь?",
    "Баг обнаружен! Я морально с тобой, держись!",
    "Ух, неприятная ошибка. Но мы и не такое чинили!",
];
pub const CLIP_ERROR_EN: &[&str] = &[
    "Red text again... We'll squash this bug together!",
    "Classic stack trace! Asking AI or debugging solo?",
    "Bug spotted! Sending you good debugging vibes.",
    "Ouch, nasty error. Nothing we can't fix though!",
];

pub const COMBO_CODE_WATCH_RU: &[&str] = &[
    "Опа, код подождёт — пора глянуть видосик, да?",
    "Сбежал от багов в YouTube? Классическая тактика.",
    "Пять минут назад кодил, а уже с попкорном. Понимаю!",
];
pub const COMBO_CODE_WATCH_EN: &[&str] = &[
    "Code can wait — video break time, huh?",
    "Escaping bugs straight into YouTube? Classic move.",
    "Coding five minutes ago, popcorn in hand now. Relatable!",
];

pub const COMBO_CODE_GAME_RU: &[&str] = &[
    "Из редактора прямо в игрушку! Видимо, баг оказался сильнее.",
    "Работу на паузу — катка сама себя не выиграет!",
    "Компилятор устал, человек устал — пора пострелять!",
];
pub const COMBO_CODE_GAME_EN: &[&str] = &[
    "Straight from IDE to gaming! Guessing the bug won round one.",
    "Work paused — those matches won't win themselves!",
    "Compiler's tired, human's tired — game on!",
];

pub const COMBO_FUN_CODE_RU: &[&str] = &[
    "Ого, какая сила воли! Вернулся к коду!",
    "Ладно, отдохнул — пора и коммит сделать. Уважаю!",
    "С возвращением в редактор! Теперь точно всё получится.",
];
pub const COMBO_FUN_CODE_EN: &[&str] = &[
    "Whoa, actual willpower! Back to coding!",
    "Break's over — time to ship a commit. Respect!",
    "Welcome back to the editor! You've got this.",
];

pub const COMBO_CODE_MUSIC_RU: &[&str] = &[
    "Код + музыка = режим бога включён!",
    "Идеальное комбо: редактор и трек на фоне. Поймал поток!",
];
pub const COMBO_CODE_MUSIC_EN: &[&str] = &[
    "Code + music = god mode activated!",
    "Elite combo: editor open and music rolling. Pure flow!",
];

pub const EASTER_EGGS_RU: &[&str] = &[
    "А ты задумывался, куда деваются файлы после очистки Корзины? В пиксельную Вальхаллу.",
    "Сижу тут на твоём рабочем столе и чувствую себя главным менеджером этого ПК.",
    "По статистике, 90% багов боятся, когда на них просто пристально смотрят. Смотрю!",
    "Секрет продуктивности: сделай глоток воды и закрой те 14 вкладок, которые «прочитаешь потом».",
    "Интересно, сколько километров твоя мышка набегала за сегодня?",
];
pub const EASTER_EGGS_EN: &[&str] = &[
    #[cfg(not(target_os = "macos"))]
    "Ever wonder where deleted files go after Recycle Bin? Straight to Pixel Valhalla.",
    #[cfg(target_os = "macos")]
    "Ever wonder where deleted files go after Trash? Straight to Pixel Valhalla.",
    "Sitting on your desktop, feeling like the unofficial CEO of this PC.",
    "90% of bugs get scared when stared at intently. I'm staring right now.",
    "Pro tip: take a sip of water and close those 14 tabs you're 'definitely reading later'.",
    "I wonder how many kilometers your mouse cursor has traveled today.",
];

pub const PERSONAL:[(&str,&str);100]=[
("Мы знакомы уже {} дн.!","We've known each other for {} days!"),
("Сегодня наша дата. {} дней вместе!","Our day! {} days together!"),
("Я посчитал. Мы вместе {} дн.","I counted {} days together."),
("У нас праздник! Со знакомства прошло {} дн.","Let's celebrate! {} days since we met."),
("Помнишь наш первый день? Прошло уже {} дн.","Remember day one? It's been {} days."),
("У нас уже {} часов вместе!","We've spent {} hours together!"),
("{} ч рядом. А сколько было кофе…","{} h together. How many coffees was that?"),
("Счётчик добрался до {} ч!","The counter hit {} hours!"),
("Вместе за экраном уже {} ч.","{} hours at this screen together."),
("Отметим наши {} часов?","Shall we celebrate our {} hours?"),
("С возвращением! Прошло {} дн.","Welcome back after {} days!"),
("{} дн. без тебя. Я успел соскучиться.","{} days away. I missed you."),
("А вот и ты! Перерыв на {} дн.","There you are after {} days!"),
("Давно не виделись. Целых {} дн.","Long time no see. {} whole days."),
("{} дн. тишины. Рад тебя видеть!","{} quiet days. Good to see you!"),
("Ты рано! Обычно мы начинаем около {}.","Early today! We usually start around {}."),
("Уже здесь? Я ждал тебя к {}.","Already here? I expected you around {}."),
("До обычных {} ещё есть время.","Plenty of time before our usual {}."),
("Сегодня опередили привычные {}.","We beat our usual {} today."),
("А я только к {} собирался проснуться.","I was going to wake up around {}."),
("Сегодня начали позже привычных {}.","Later than our usual {} today."),
("Обычно к {} мы уже тут.","We're usually here by {}."),
("Я ждал тебя к {}. Привет!","I expected you around {}. Hello!"),
("На часах давно за {}. Как дела?","Well past {}. How are you?"),
("Сегодня без спешки. Обычно стартуем в {}.","Taking it easy. We usually start at {}."),
("О, {}! Давно не открывали.","Oh, {}! It's been a while."),
("С возвращением, {}!","Welcome back, {}!"),
("Я уже и забыл про {}.","I nearly forgot about {}."),
("Снова {}? Больше двух недель прошло!","{} again? It's been a couple of weeks!"),
("Знакомое лицо. Мы давно не виделись с {}.","A familiar face. Long time no see, {}."),
("Опять {}? Я уже выучил припев.","{} again? I know the chorus by now."),
("{} сегодня уже в третий раз!","Third time today for {}!"),
("Кажется, сегодня хит дня — {}.","Today's hit must be {}."),
("Снова {}. Подпевать можно?","{} again. Can I sing along?"),
("Третий заход! {}.","Round three! {}."),
("Часто вижу у нас {}.","I often see {} here."),
("Мы с {} почти соседи.","{} is practically a neighbor."),
("В {} мы проводим немало времени.","We spend quite a while in {}."),
("Узнаю постоянного гостя — {}.","A regular visitor — {}."),
("Среди любимых программ у нас {}.","{} is among our favorite apps."),
("А я помню эту песню — {}.","I remember this song — {}."),
("Уже могу напевать {}.","I can hum {} by now."),
("В нашей личной подборке точно есть {}.","{} belongs on our playlist."),
("Часто слушаем {}. Включим ещё?","We often play {}. Once more?"),
("Кажется, тебе нравится {}.","I think you like {}."),
("У нас в наушниках часто звучит {}.","{} often plays in our headphones."),
("Вспомнил, кого мы слушаем. {}!","I remembered who we listen to. {}!"),
("Мне уже знакомо это имя — {}.","I know that name by now — {}."),
("В нашем эфире частый гость — {}.","A regular on our airwaves — {}."),
("Я бы узнал {} с пары нот.","I'd recognize {} from a few notes."),
("Я запомнил наш график. {}.","I remember our schedule. {}."),
("Моя подсказка для будильника — {}.","My alarm clock tip — {}."),
("Вот когда мы обычно встречаемся. {}.","Here's when we usually meet. {}."),
("Кажется, у нас свой режим. {}.","Seems we have a routine. {}."),
("Я уже знаю, когда ждать тебя. {}.","I know when to expect you. {}."),
("Запомнил, когда мы заканчиваем. {}.","I remember when we wrap up. {}."),
("Мой ориентир для отдыха — {}.","My cue to rest — {}."),
("Вот когда мы обычно прощаемся. {}.","When we usually say goodbye. {}."),
("Я сверился с нашими вечерами. {}.","I checked our evenings. {}."),
("Похоже, я знаю конец рабочего дня. {}.","I think I know when our day ends. {}."),
("Узнаю нашу привычку. {}.","I know this routine. {}."),
("У нас есть любимая последовательность. {}.","We have a favorite sequence. {}."),
("Кажется, я научился угадывать следующий шаг. {}.","I can guess the next step. {}."),
("Заметил, как часто одно идёт за другим? {}.","Seen how often one follows the other? {}."),
("Я бы поставил на такой порядок. {}.","I'd bet on this order. {}."),
("По-моему, это уже традиция. {}.","I think it's a tradition. {}."),
("Есть у нас один ритуал. {}.","We have a ritual. {}."),
("Я даже время запомнил. {}.","I even remember the time. {}."),
("На моих часах есть особая отметка. {}.","A special mark on my clock. {}."),
("У нас в это время часто бывает так. {}.","We often do this around then. {}."),
("Сравнил две недели. {}.","I compared two weeks. {}."),
("У нас кое-что изменилось за неделю. {}.","Something changed last week. {}."),
("Смотри, как поменялся наш ритм. {}.","Look how our rhythm changed. {}."),
("Заметная разница за неделю. {}.","Quite a weekly change. {}."),
("Я заглянул в недельные итоги. {}.","I checked the weekly totals. {}."),
("Помню самый активный день. {} за ПК!","Our busiest day. {} at the PC!"),
("Наш максимум активности за день — {}.","Our most active day reached {}."),
("Однажды набралось целых {} за день.","Once we clocked {} in a day."),
("Самый насыщенный день у нас длился {} активности.","We logged {} on our busiest day."),
("Вот наш дневной рекорд — {}.","Our daily best — {}."),
("Бывало, мы сидели {} подряд.","We once spent {} straight here."),
("Самая длинная сессия — {}. Помнишь?","Longest session — {}. Remember?"),
("Однажды мы не отвлекались целых {}.","We once kept going for {}."),
("{} подряд за ПК. Пора бы и размяться.","{} straight at the PC. A stretch sounds good."),
("Помню наш марафон на {}.","I remember our {} marathon."),
("Твой рекорд печати — {}!","Your typing record — {}!"),
("Я всё ещё помню эти {} на клавиатуре.","I still remember those {} on the keyboard."),
("Когда ты разогнался до {}, я еле успевал.","I could barely keep up at {}."),
("Наш клавиатурный максимум — {}.","Our keyboard best — {}."),
("Сможем побить {} при печати?","Can we beat {} at typing?"),
("За месяц после полуночи сидели уже {} раз.","{} late nights this month."),
("Считаю наши ночные смены. Уже {} за 30 дней.","Counting our late nights. {} in 30 days."),
("Я помню {} ночей за экраном за последний месяц.","I remember {} nights here in the past month."),
("Полночь нас не останавливает. {} ночей за месяц.","Midnight doesn't stop us. {} nights in a month."),
("У меня в календаре {} ночных посиделок за месяц.","I count {} late nights in the past month."),
("Самый активный час работы начинается в {}.","Our busiest work hour starts at {}."),
("Больше всего печатаем или кодим около {}.","We type or code the most around {}."),
("Пик нашей работы — около {}.","Our work peaks around {}."),
("К {} мне стоит размять пальцы.","I should warm up my fingers by {}."),
("Знаю, когда готовить кофе для работы. К {}!","I know when to make coffee for work. By {}!"),
];

pub fn mac_text(lang: Lang, key: &str) -> &'static str {
    match key {
        "notifications" => tr(lang, "Уведомления macOS", "macOS notifications"),
        "update_failed" => tr(lang, "Не удалось установить обновление. Скачай DMG со страницы релиза и установи вручную.", "Update failed. Download the DMG from the release page and install it manually."),
        "access" => tr(lang, "Открыть Универсальный доступ", "Open Accessibility settings"),
        "banners" => tr(lang, "Разреши Pixel Pal доступ в разделе «Универсальный доступ». Питомец читает текст видимых баннеров и может показывать его на подключённом Android.", "Allow Pixel Pal in Accessibility. The pet reads visible banner text and can show it on the paired Android display."),
        "audio" => tr(lang, "Для эквалайзера разреши запись системного звука. Звук анализируется локально и не сохраняется.", "Allow system audio capture for the equalizer. Audio is analyzed locally and never saved."),
        "react" => tr(lang, "Реагировать на баннеры уведомлений", "React to notification banners"),
        "keyboard" => tr(lang, "Клавиатура →", "Keyboard →"),
        "keys" => tr(lang, "Если сочетание занято, проверь системные сочетания клавиш.", "Check system keyboard shortcuts if a combination is taken."),
        "login" => tr(lang, "Запускать при входе в систему", "Start at login"),
        "dock" => tr(lang, "Стоять над Dock", "Stand above the Dock"),
        "dock_hint" => tr(lang, "Подними питомца и отпусти, чтобы он упал обратно.", "Lift the companion and let go to watch it fall back down."),
        "uptime" => tr(lang, "Сколько прошло с запуска macOS", "Time since macOS started"),
        _ => "",
    }
}

#[cfg(target_os = "macos")]
pub fn capture_error(lang: Lang) -> &'static str {
    tr(lang, "Не удалось сделать снимок. Проверь доступ к записи экрана в настройках macOS.", "Capture failed. Check Screen Recording access in macOS settings.")
}
