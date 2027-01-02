use maa_xxl::user_info::{catalog::*, Ownership, ScanOptions};

#[test]
fn unverified_or_skipped_fields_never_erase_the_last_observation() {
    let mut book = Book::default();
    let mut p = Observation::owned("样例甲");
    p.level = Some(12);
    p.stars = Some(5);
    p.hearts = Some(3);
    p.skills = Some([2, 3, 4]);
    p.costumes.insert("样例甲·脱衣".into(), Ownership::Pending);
    let full = ScanOptions {
        skills: true,
        ..Default::default()
    };
    book.record(p.clone(), &full, 100);
    let first = book.history.len();
    book.record(p.clone(), &full, 101);
    assert_eq!(book.history.len(), first);
    p.level = None;
    p.skills = None;
    p.costumes.clear();
    book.record(p.clone(), &ScanOptions::default(), 105);
    let hero = &book.partners["样例甲"];
    assert_eq!(hero.level.value, Some(12));
    assert_eq!(hero.level.at, 101);
    assert!(hero.level.stale);
    assert!(!hero.skills.stale);
    assert_eq!(hero.outfit(), Dress::Pending);
    assert_eq!(hero.skills.value, Some([2, 3, 4]));
    book.record(p, &full, 106);
    assert!(book.partners["样例甲"].skills.stale);
    assert_eq!(book.history.len(), first);
}

#[test]
fn prompts_require_confirmed_costs_and_current_inventory() {
    let mut book = Book::default();
    let mut p = Observation::owned("样例乙");
    p.stars = Some(4);
    p.shards = Some(20);
    p.runes = Some(RuneInfo {
        unlocked: 2,
        total: 6,
        next: vec![("素材甲".into(), 2)],
        ..Default::default()
    });
    p.costumes.insert("初始造型".into(), Ownership::Wearing);
    p.costumes.insert("样例乙·脱衣".into(), Ownership::Owned);
    book.record(
        p,
        &ScanOptions {
            runes: true,
            ..Default::default()
        },
        1,
    );
    assert_eq!(book.partners["样例乙"].outfit(), Dress::Unlocked);
    assert!(!book.hints("样例乙").contains("可升星"));
    book.item("样例乙碎片", 18, Some(Category::Fragment), 2);
    assert!(book.hints("样例乙").contains("还差 2"));
    book.item("样例乙碎片", 20, Some(Category::Fragment), 3);
    assert!(book.hints("样例乙").contains("可升星"));
    assert!(!book.hints("样例乙").contains("可解锁符文"));
    book.item("素材甲", 2, Some(Category::Material), 4);
    assert!(book.hints("样例乙").contains("可解锁符文"));
    let data = serde_json::to_string(&book).unwrap();
    let restored: Book = serde_json::from_str(&data).unwrap();
    assert_eq!(book.hints("样例乙"), restored.hints("样例乙"));
    assert!(restored
        .history
        .iter()
        .any(|c| c.change.contains("18 → 20")));
}

#[test]
fn append_keeps_original_choices_and_does_not_restrict_all_partners() {
    let names = vec!["甲".to_owned(), "乙".to_owned()];
    let mut scan = ScanOptions::default();
    assert!(!scan.add_partners(&names));
    assert!(!scan.only);
    scan.roles = false;
    scan.categories = [true, false, true];
    assert!(scan.add_partners(&names));
    assert!(scan.roles && scan.only && scan.bag);
    assert_eq!(scan.categories, [true, false, true]);
    assert!(!scan.add_partners(&names));
    assert_eq!(scan.names, names);
}

#[test]
fn unknown_account_cannot_replace_any_offline_profile() {
    let mut library = Library::default();
    assert!(library.profile(None, "未核实").is_none());
    let first = library.profile(Some("offline-a"), "离线版 大号").unwrap();
    first.item("样例材料", 13, Some(Category::Material), 100);
    let second = library.profile(Some("offline-b"), "离线版 小号").unwrap();
    assert!(second.items.is_empty());
    second.item("样例材料", 12, Some(Category::Material), 120);
    let saved = serde_json::to_string(&library).unwrap();
    let mut loaded: Library = serde_json::from_str(&saved).unwrap();
    assert!(loaded.profile(Some(""), "离线版 大号").is_none());
    assert_eq!(
        loaded.accounts["offline-a"].book.items["样例材料"]
            .count
            .value,
        Some(13)
    );
    assert_eq!(
        loaded.accounts["offline-b"].book.items["样例材料"]
            .count
            .value,
        Some(12)
    );
}
