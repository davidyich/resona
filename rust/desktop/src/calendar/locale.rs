//! Presentation only. Calendar storage and editable ISO fields stay locale-independent.
use crate::style::Language;
use jiff::civil::Date;

pub(crate) fn weekday(day: Date, l: Language) -> &'static str {
    let names = match l {
        Language::Ru => ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
        Language::En => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        Language::Es => ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"],
        Language::Pt => ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"],
        Language::Zh => ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
    };
    names[day.weekday().to_monday_zero_offset() as usize]
}

// Unlike the Monday-first calendar grid, stored schedules number Sunday as zero.
pub(crate) fn weekday_name(sunday_zero: usize, l: Language) -> &'static str {
    let names = match l {
        Language::Ru => [
            "воскресенье",
            "понедельник",
            "вторник",
            "среда",
            "четверг",
            "пятница",
            "суббота",
        ],
        Language::En => [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ],
        Language::Es => [
            "domingo",
            "lunes",
            "martes",
            "miércoles",
            "jueves",
            "viernes",
            "sábado",
        ],
        Language::Pt => [
            "domingo",
            "segunda-feira",
            "terça-feira",
            "quarta-feira",
            "quinta-feira",
            "sexta-feira",
            "sábado",
        ],
        Language::Zh => [
            "星期日",
            "星期一",
            "星期二",
            "星期三",
            "星期四",
            "星期五",
            "星期六",
        ],
    };
    names[sunday_zero % 7]
}

pub(super) fn month(date: Date, l: Language, alone: bool) -> &'static str {
    let names = match l {
        Language::Ru if alone => [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ],
        Language::Ru => [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ],
        Language::En => [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
        Language::Es => [
            "enero",
            "febrero",
            "marzo",
            "abril",
            "mayo",
            "junio",
            "julio",
            "agosto",
            "septiembre",
            "octubre",
            "noviembre",
            "diciembre",
        ],
        Language::Pt => [
            "janeiro",
            "fevereiro",
            "março",
            "abril",
            "maio",
            "junho",
            "julho",
            "agosto",
            "setembro",
            "outubro",
            "novembro",
            "dezembro",
        ],
        Language::Zh => [
            "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月",
        ],
    };
    names[(date.month() - 1) as usize]
}

fn short_month(date: Date, l: Language) -> &'static str {
    let names = match l {
        Language::Ru => [
            "янв.",
            "февр.",
            "мар.",
            "апр.",
            "мая",
            "июн.",
            "июл.",
            "авг.",
            "сент.",
            "окт.",
            "нояб.",
            "дек.",
        ],
        Language::En => [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
        Language::Es => [
            "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
        ],
        Language::Pt => [
            "jan.", "fev.", "mar.", "abr.", "mai.", "jun.", "jul.", "ago.", "set.", "out.", "nov.",
            "dez.",
        ],
        Language::Zh => return month(date, l, false),
    };
    names[(date.month() - 1) as usize]
}

pub(crate) fn month_year(date: Date, l: Language) -> String {
    let name = month(date, l, true);
    let year = date.year();
    match l {
        Language::En | Language::Ru => format!("{name} {year}"),
        Language::Es | Language::Pt => format!("{name} de {year}"),
        Language::Zh => format!("{year}年{name}"),
    }
}

pub(crate) fn numeric_date(l: Language) -> &'static str {
    match l {
        Language::Ru => "%d.%m.%Y",
        Language::En => "%m/%d/%Y",
        Language::Es | Language::Pt => "%d/%m/%Y",
        Language::Zh => "%Y/%m/%d",
    }
}

pub(crate) fn date_label(date: Date, l: Language, year: bool, short: bool) -> String {
    let m = if short {
        short_month(date, l)
    } else {
        month(date, l, false)
    };
    let d = date.day();
    let y = date.year();
    match (l, year) {
        (Language::Ru, true) => format!("{d} {m} {y} г."),
        (Language::Ru, false) => format!("{d} {m}"),
        (Language::En, true) => format!("{m} {d}, {y}"),
        (Language::En, false) => format!("{m} {d}"),
        (Language::Es | Language::Pt, true) if short => format!("{d} {m} {y}"),
        (Language::Es | Language::Pt, false) if short => format!("{d} {m}"),
        (Language::Es | Language::Pt, true) => format!("{d} de {m} de {y}"),
        (Language::Es | Language::Pt, false) => format!("{d} de {m}"),
        (Language::Zh, true) => format!("{y}年{m}{d}日"),
        (Language::Zh, false) => format!("{m}{d}日"),
    }
}

pub(super) fn period(first: Date, last: Date, today: Date, l: Language, compact: bool) -> String {
    let one = |d: Date, year: bool| {
        if !compact {
            return date_label(d, l, year, false);
        }
        match l {
            Language::Ru => format!("{:02}.{:02}", d.day(), d.month()),
            Language::En | Language::Zh => format!("{}/{}", d.month(), d.day()),
            Language::Es | Language::Pt => format!("{:02}/{:02}", d.day(), d.month()),
        }
    };
    let another_year = last.year() != today.year();
    if first == last {
        return one(first, another_year);
    }
    let spans_year = first.year() != last.year();
    if spans_year || first.month() != last.month() {
        return format!(
            "{}–{}",
            one(first, spans_year),
            one(last, another_year || spans_year)
        );
    }
    match l {
        Language::Ru | Language::Es | Language::Pt => {
            format!("{}–{}", first.day(), one(last, another_year))
        }
        Language::Zh if !compact => format!("{}至{}日", one(first, another_year), last.day()),
        Language::En if !compact && another_year => {
            format!("{}–{}, {}", one(first, false), last.day(), first.year())
        }
        Language::En | Language::Zh => format!("{}–{}", one(first, false), last.day()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Language::{En, Es, Pt, Ru, Zh};
    use jiff::civil::date;

    #[test]
    fn picker_and_schedule_agree_on_sunday() {
        let day = date(2026, 3, 1);
        for (lang, short, name) in [
            (Ru, "Вс", "воскресенье"),
            (En, "Sun", "Sunday"),
            (Es, "dom", "domingo"),
            (Pt, "dom", "domingo"),
            (Zh, "周日", "星期日"),
        ] {
            assert_eq!(weekday(day, lang), short);
            assert_eq!(weekday_name(0, lang), name);
        }
    }

    #[test]
    fn headings_and_numeric_dates_follow_the_selected_locale() {
        let day = date(2026, 3, 5);
        for (lang, heading, numeric) in [
            (Ru, "Март 2026", "05.03.2026"),
            (En, "March 2026", "03/05/2026"),
            (Es, "marzo de 2026", "05/03/2026"),
            (Pt, "março de 2026", "05/03/2026"),
            (Zh, "2026年3月", "2026/03/05"),
        ] {
            assert_eq!(month_year(day, lang), heading);
            assert_eq!(day.strftime(numeric_date(lang)).to_string(), numeric);
        }
    }

    #[test]
    fn ranges_collapse_repeated_parts_and_keep_both_years_across_new_year() {
        let today = date(2025, 12, 31);
        let first = date(2026, 3, 1);
        let last = date(2026, 3, 7);
        for (lang, label) in [
            (Ru, "1–7 марта 2026 г."),
            (En, "March 1–7, 2026"),
            (Es, "1–7 de marzo de 2026"),
            (Pt, "1–7 de março de 2026"),
            (Zh, "2026年3月1日至7日"),
        ] {
            assert_eq!(period(first, last, today, lang, false), label);
        }
        assert_eq!(
            period(today, date(2026, 1, 6), today, Zh, false),
            "2025年12月31日–2026年1月6日"
        );
    }
}
