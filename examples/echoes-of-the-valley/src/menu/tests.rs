use super::*;
use FrameThreadPolicy::*;

#[test]
fn old_preferences_keep_display_and_controls_and_default_to_system() {
    let mut settings: Settings =
        serde_json::from_str(r#"{"high":true,"volume":0,"sensitivity":7}"#).unwrap();
    assert!(settings.high);
    assert_eq!(settings.volume, 0);
    assert_eq!(settings.sensitivity, 7);
    assert_eq!(settings.frame_thread, System);
    for mode in [System, HighQos, CpuSets] {
        settings.frame_thread = mode;
        let loaded: Settings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        assert_eq!(loaded.frame_thread, mode);
        assert!(loaded.high);
    }
}

#[test]
fn frame_thread_changes_wrap_and_back_still_returns_to_pause() {
    let mut menu = Menu {
        #[cfg(all(windows, feature = "editor"))]
        editor: None,
        page: Page::Options,
        from: Page::Pause,
        row: 2,
        pad: false,
        settings: Settings::default(),
        has_save: true,
        applied_cpu: System,
    };
    let command = |row, adjust, select| Command {
        row,
        adjust,
        select,
        ..Command::default()
    };
    assert!(matches!(menu.route(&command(1, 0, false)), Effect::Stay));
    assert_eq!(menu.items()[menu.row], Item::FrameThread);
    for (step, expected) in [
        (1, HighQos),
        (1, CpuSets),
        (1, System),
        (-1, CpuSets),
        (-1, HighQos),
        (-1, System),
        (0, HighQos),
    ] {
        assert!(matches!(
            menu.route(&command(0, step, step == 0)),
            Effect::Settings
        ));
        assert_eq!(menu.settings.frame_thread, expected);
        assert!(!menu.settings.high);
    }
    assert!(matches!(menu.route(&command(1, 1, false)), Effect::Stay));
    assert_eq!(menu.items()[menu.row], Item::Back);
    assert!(matches!(menu.route(&command(0, 0, true)), Effect::Stay));
    assert_eq!(menu.page, Page::Pause);
    assert_eq!(menu.settings.frame_thread, HighQos);
}
