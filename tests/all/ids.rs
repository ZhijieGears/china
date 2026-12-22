use china::*;

#[test]
fn cards_are_read_and_checked() {
    let card = id_card("110105 19491231 002X").unwrap();
    assert_eq!(
        (card.holder, card.region.as_str()),
        (Holder::Citizen, "110105")
    );
    assert_eq!(
        id_card("１１０１０５１９４９１２３１００２ｘ").unwrap(),
        card
    );
    // The same person before 1999.
    assert_eq!(id_card("110105491231002").unwrap(), card);
    let wrong = |text: &str| id_card(text).unwrap_err();
    assert_eq!(wrong("110105194912310021"), Error::BadCheck);
    assert_eq!(wrong("110105491331002"), Error::BadDate);
    assert_eq!(wrong("1101054912310"), Error::BadLength);
    assert_eq!(wrong("11010549123100X"), Error::BadCharacter);
    assert_eq!(wrong("010105491231002"), Error::BadRegion);
    assert_eq!(wrong("一二三四五六"), Error::BadLength);
    assert_eq!(wrong(""), Error::BadLength);
}

#[test]
fn others_than_citizens_have_cards_too() {
    // From the ministries' own examples of the two cards.
    let holder = |first: &str| {
        (0..11)
            .map(|n| "10X98765432".chars().nth(n).unwrap())
            .find_map(|last| id_card(&format!("{first}{last}")).ok())
            .unwrap()
    };
    assert_eq!(holder("81000019900101123").holder, Holder::HongKong);
    assert_eq!(holder("82000019900101123").holder, Holder::Macau);
    assert_eq!(holder("83000019900101123").holder, Holder::Taiwan);
    let foreign = holder("91184019810301123");
    assert_eq!(foreign.holder, Holder::Foreigner);
    assert!(!foreign.female);
}

#[test]
fn companies_are_read_and_checked() {
    let code = credit_code("91350100m000100y43").unwrap();
    assert_eq!(code.region, "350100");
    assert_eq!(organisation_code(&code.organisation).unwrap(), "M000100Y4");
    assert!(!credit_code("12100000400000624D").unwrap().business);
    let wrong = |text: &str| credit_code(text).unwrap_err();
    assert_eq!(wrong("91350100M000100Y44"), Error::BadCheck);
    // I, O, S, V and Z are never in one.
    assert_eq!(wrong("9135O100M000100Y43"), Error::BadCharacter);
    assert_eq!(wrong("91350100M000100Y4"), Error::BadLength);
    assert_eq!(
        wrong("９１３５０１００M０００１００Y４中"),
        Error::BadCharacter
    );
    assert_eq!(
        organisation_code("D2143569-1").unwrap_err(),
        Error::BadCheck
    );
    assert_eq!(
        organisation_code("中文中文中文中文中").unwrap_err(),
        Error::BadCharacter
    );
}

#[test]
fn tax_numbers_are_told_apart() {
    assert!(matches!(
        tax_number("91350100M000100Y43"),
        Ok(TaxNumber::Company(_))
    ));
    assert!(matches!(
        tax_number("11010519491231002X"),
        Ok(TaxNumber::Person(_))
    ));
    assert_eq!(
        tax_number("350100 123456789"),
        Ok(TaxNumber::Other("350100123456789".to_owned()))
    );
    assert_eq!(tax_number("91350100M000100Y44"), Err(Error::BadCheck));
    assert_eq!(tax_number("91430100******1234"), Err(Error::BadCharacter));
    assert_eq!(tax_number("12345"), Err(Error::BadLength));
}

#[test]
fn phones_are_read() {
    for text in [
        "13800138000",
        "+86 138 0013 8000",
        "008613800138000",
        "8613800138000",
        "(+86)138-0013-8000",
    ] {
        assert_eq!(mobile(text).unwrap(), "13800138000", "{text}");
    }
    assert_eq!(mobile("12800138000"), Err(Error::BadRegion));
    assert_eq!(mobile("1380013800"), Err(Error::BadLength));
    assert_eq!(mobile("+49 15112345678"), Err(Error::BadCharacter));
    assert_eq!(mobile("+4915112345678"), Err(Error::BadCharacter));
}

#[test]
fn plates_are_read() {
    let kind = |text: &str| plate(text).map(|p| p.kind);
    for (text, is) in [
        ("京A12345", PlateKind::Ordinary),
        ("沪B·D1234", PlateKind::Ordinary),
        ("粤BD12345", PlateKind::Electric),
        ("粤B12345D", PlateKind::Electric),
        ("粤BDK2345", PlateKind::Electric),
        ("粤Z1234港", PlateKind::Special),
        ("鲁B1234学", PlateKind::Special),
        ("使014578", PlateKind::Diplomat),
        ("沪A0123领", PlateKind::Diplomat),
    ] {
        assert_eq!(kind(text), Ok(is), "{text}");
    }
    assert_eq!(plate(" 京a·1234 5").unwrap().number, "京A12345");
    assert_eq!(kind("东A12345"), Err(Error::BadRegion));
    assert_eq!(kind("京A1234O"), Err(Error::BadCharacter));
    assert_eq!(kind("京A1234567"), Err(Error::BadLength));
    assert_eq!(kind("京A1"), Err(Error::BadLength));
    assert_eq!(kind("京AABCDEF"), Err(Error::BadCharacter));
}
