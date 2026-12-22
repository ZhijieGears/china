use china::{Error, in_words, of_words};

/// The examples of the central bank's rules for cheques.
#[test]
fn amounts_are_written_as_the_bank_asks() {
    for (fen, words) in [
        (140_950, "壹仟肆佰零玖圆伍角"),
        (600_714, "陆仟零柒圆壹角肆分"),
        (168_032, "壹仟陆佰捌拾圆叁角贰分"),
        (10_700_053, "壹拾万柒仟圆伍角叁分"),
        (1_640_902, "壹万陆仟肆佰零玖圆零贰分"),
        (32_504, "叁佰贰拾伍圆零肆分"),
        (0, "零圆整"),
        (5, "伍分"),
        (50, "伍角"),
        (100, "壹圆整"),
        (1_000, "壹拾圆整"),
        (100_000_500, "壹佰万零伍圆整"),
        (10_000_000_000, "壹亿圆整"),
        (10_000_010_000, "壹亿零壹佰圆整"),
        (10_010_000_000, "壹亿零壹拾万圆整"),
        (100_000_000_000_000, "壹万亿圆整"),
        (100_050_000_000_000, "壹万零伍亿圆整"),
        (-6_398_210, "负陆万叁仟玖佰捌拾贰圆壹角"),
    ] {
        assert_eq!(in_words(fen), words);
    }
}

#[test]
fn what_is_written_is_read_back() {
    let mut fen = 1_i64;
    let mut step = 7_i64;
    while fen < i64::MAX / 40 {
        for one in [fen, -fen, fen / 1000 * 1000, fen / 1_000_000 * 1_000_000] {
            assert_eq!(of_words(&in_words(one)), Ok(one), "{}", in_words(one));
        }
        fen = fen * 13 / 10 + step;
        step = step * 5 % 9973;
    }
    for one in [i64::MAX, -i64::MAX] {
        assert_eq!(of_words(&in_words(one)), Ok(one));
    }
}

#[test]
fn others_write_it_differently() {
    for (words, fen) in [
        ("人民币：壹仟陆佰捌拾元零叁角贰分", 168_032),
        ("壹拾万零柒仟元伍角叁分", 10_700_053),
        ("壹圆零角伍分", 105),
        ("叁佰圆正", 30_000),
        ("伍角整", 50),
        ("十二元", 1_200),
        ("一万亿元", 100_000_000_000_000),
        ("貳萬圓整", 2_000_000),
        ("（负数）陆万叁仟玖佰捌拾贰元壹角", -6_398_210),
        (" 柒佰伍拾陆 元 陆角叁分", 75_663),
    ] {
        assert_eq!(of_words(words), Ok(fen), "{words}");
    }
}

#[test]
fn what_is_no_amount_is_refused() {
    for words in [
        "",
        "圆",
        "整",
        "壹佰",
        "壹佰贰",
        "壹拾佰圆",
        "壹贰圆",
        "佰圆",
        "零佰圆",
        "亿圆",
        "壹万万圆",
        "壹圆贰",
        "壹分贰角",
        "壹圆壹角壹角",
        "壹圆整整",
        "abc",
        "100",
        "壹圆 abc",
        "玖仟玖佰玖拾玖万亿亿圆",
    ] {
        assert_eq!(of_words(words), Err(Error::BadWords), "{words}");
    }
}
