//! Menu state and navigation shared by the window and input replay.
use crate::controls::Command;
use sashiko::{FrameThreadPolicy, save::SaveData};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Title,
    Confirm,
    Play,
    Pause,
    Help,
    Options,
    Defeat,
    End,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Settings {
    pub volume: u8,
    pub sensitivity: u8,
    pub high: bool,
    // Existing version-one options files predate the Windows preference.
    #[serde(default)]
    pub frame_thread: FrameThreadPolicy,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 6,
            sensitivity: 5,
            high: false,
            frame_thread: FrameThreadPolicy::System,
        }
    }
}
pub fn cpu_label(policy: FrameThreadPolicy) -> &'static str {
    match policy {
        FrameThreadPolicy::System => "OS 自動",
        FrameThreadPolicy::HighQos => "HighQoS",
        FrameThreadPolicy::CpuSets => "CPU Sets",
    }
}

impl SaveData for Settings {
    const VERSION: u32 = 1;
    fn validate(&self) -> std::io::Result<()> {
        if self.volume > 10 || !(1..=10).contains(&self.sensitivity) {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Continue,
    New,
    Erase,
    Help,
    Options,
    Exit,
    Back,
    Volume,
    Sensitivity,
    Quality,
    FrameThread,
    Resume,
    Retry,
    Title,
}
impl Item {
    pub fn label(self) -> &'static str {
        use Item::*;
        match self {
            Continue => "つづきから",
            New => "はじめから",
            Erase => "記録を消して始める",
            Help => "操作方法",
            Options => "設定",
            Exit => "終了",
            Back => "戻る",
            Volume => "音量",
            Sensitivity => "視点感度",
            Quality => "描画品質",
            FrameThread => "CPU 設定",
            Resume => "探索に戻る",
            Retry => "記録地点から",
            Title => "タイトルへ",
        }
    }
}
pub struct Menu {
    #[cfg(all(windows, feature = "editor"))]
    pub editor: Option<crate::desktop::editor::Editor>,
    pub page: Page,
    pub from: Page,
    pub row: usize,
    pub pad: bool,
    pub settings: Settings,
    pub applied_cpu: FrameThreadPolicy,
    pub has_save: bool,
}
impl Menu {
    pub fn show(&mut self, page: Page) {
        self.page = page;
        self.row = 0;
    }
    pub fn items(&self) -> &'static [Item] {
        use Item::*;
        match self.page {
            Page::Title if self.has_save => &[Continue, New, Help, Options, Exit],
            Page::Title => &[New, Help, Options, Exit],
            Page::Confirm => &[Back, Erase],
            Page::Options => &[Volume, Sensitivity, Quality, FrameThread, Back],
            Page::Pause => &[Resume, Help, Options, Retry, Title],
            Page::Defeat => &[Retry, Title],
            Page::Help | Page::End => &[Back],
            Page::Play => &[],
        }
    }
}

pub enum Effect {
    Play,
    Stay,
    Start(bool),
    Settings,
    Exit,
}

impl Menu {
    pub fn route(&mut self, c: &Command) -> Effect {
        let m = self;
        if m.page == Page::Play {
            if c.pause {
                m.show(Page::Pause);
                return Effect::Stay;
            }
            return Effect::Play;
        }
        if c.back || c.pause {
            match m.page {
                Page::Pause => m.show(Page::Play),
                Page::Help | Page::Options => m.show(m.from),
                Page::End | Page::Defeat | Page::Confirm => m.show(Page::Title),
                _ => (),
            }
            return Effect::Stay;
        }
        let n = m.items().len() as i32;
        m.row = (m.row as i32 + c.row).rem_euclid(n) as usize;
        let item = m.items()[m.row];
        if m.page == Page::Options && item != Item::Back && (c.adjust != 0 || c.select) {
            let delta = if c.adjust == 0 { 1 } else { c.adjust };
            let s = &mut m.settings;
            match item {
                Item::Volume => s.volume = (s.volume as i32 + delta).clamp(0, 10) as u8,
                Item::Sensitivity => {
                    s.sensitivity = (s.sensitivity as i32 + delta).clamp(1, 10) as u8
                }
                Item::Quality => s.high = !s.high,
                Item::FrameThread => {
                    use FrameThreadPolicy::*;
                    s.frame_thread = match (s.frame_thread, delta > 0) {
                        (System, true) | (CpuSets, false) => HighQos,
                        (HighQos, true) | (System, false) => CpuSets,
                        _ => System,
                    };
                }
                _ => return Effect::Stay,
            }
            return Effect::Settings;
        } else if c.select {
            use Item::*;
            match item {
                Continue | Retry => return Effect::Start(false),
                New if m.has_save => m.show(Page::Confirm),
                New | Erase => return Effect::Start(true),
                Help => {
                    m.from = m.page;
                    m.show(Page::Help);
                }
                Options => {
                    m.from = m.page;
                    m.show(Page::Options);
                }
                Back if matches!(m.page, Page::Options | Page::Help) => m.show(m.from),
                Back | Title => m.show(Page::Title),
                Resume => m.show(Page::Play),
                Exit => return Effect::Exit,
                Volume | Sensitivity | Quality | FrameThread => (),
            }
        }

        Effect::Stay
    }
}

#[cfg(test)]
mod tests;
