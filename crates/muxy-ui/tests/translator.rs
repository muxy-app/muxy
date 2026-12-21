use muxy_ui::l10n::{english, set_translator, tr};

#[test]
fn worker_threads_share_the_host_translator_unless_test_support_is_enabled() {
    set_translator(|key, args| format!("A {}", english(key, args)));
    let worker = std::thread::spawn(|| {
        let initial = tr!("%lld", 2);
        set_translator(|key, args| format!("B {}", english(key, args)));
        assert_eq!(tr!("%lld", 3).as_str(), "B 3");
        initial
    });
    let initial = worker.join().unwrap();
    if cfg!(feature = "test-support") {
        assert_eq!(initial.as_str(), "2");
        assert_eq!(tr!("%lld", 1).as_str(), "A 1");
    } else {
        assert_eq!(initial.as_str(), "A 2");
        assert_eq!(tr!("%lld", 1).as_str(), "B 1");
    }
}
