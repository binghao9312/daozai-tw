//! 插件开发者工具中的模板、校验与指南。

use super::{market, option_card, settings_control_row, settings_hint};
use eframe::egui;
use std::path::PathBuf;

pub(super) const GUIDE: &str =
    "https://github.com/Renly1994/xiaotang-daozai-plugins/blob/main/docs/author-submission.md";

#[derive(Clone, Default)]
pub(super) struct AuthorTools {
    draft: Option<TemplateDraft>,
    notice: Option<Notice>,
}

#[derive(Clone, Default)]
struct TemplateDraft {
    id: String,
    name: String,
    author: String,
}

#[derive(Clone)]
enum Notice {
    Created(PathBuf),
    Valid(String),
    Error(String),
}

pub(super) enum Action {
    Create,
    Validate,
}

fn template_id_error(id: &str) -> Option<&'static str> {
    if id.bytes().any(|byte| byte.is_ascii_uppercase()) {
        Some("請將外掛 ID 中的大寫字母改成小寫。")
    } else {
        (!super::super::valid_id(id)).then_some("請按上方格式填寫外掛 ID。")
    }
}

impl AuthorTools {
    /// 直接进入「从模板创建」表单，教程里的按钮用。
    pub(super) fn template() -> Self {
        Self {
            draft: Some(TemplateDraft::default()),
            notice: None,
        }
    }

    /// 刚创建好的插件文件夹。
    pub(super) fn created_dir(&self) -> Option<&std::path::Path> {
        match self.notice.as_ref() {
            Some(Notice::Created(manifest)) => manifest.parent(),
            _ => None,
        }
    }

    pub(super) fn creating(&self) -> bool {
        self.draft.is_some()
    }

    pub(super) fn menu(
        &mut self,
        ui: &mut egui::Ui,
        watching: &mut bool,
        logs: &[String],
    ) -> Option<Action> {
        if option_card(
            ui,
            "從模板建立",
            "生成可編輯的發薪倒計時外掛、封面和許可證",
            false,
        ) {
            self.draft = Some(TemplateDraft::default());
            self.notice = None;
            ui.ctx().request_repaint();
        }
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("本地校驗")
                .on_hover_text("選擇 plugin.json，檢查清單、入口和封面並試跑卡片")
                .clicked()
            {
                action = Some(Action::Validate);
            }
            if ui.link("投稿指南").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(GUIDE));
            }
        });
        ui.checkbox(watching, "監視檔案變化");
        ui.collapsing("指令碼日誌", |ui| {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(500));
            if logs.is_empty() {
                settings_hint(ui, "本地外掛執行後，日誌顯示在這裡。");
            }
            egui::ScrollArea::vertical()
                .max_height(145.0)
                .show(ui, |ui| {
                    for line in logs {
                        ui.label(line);
                    }
                });
        });
        self.show_notice(ui);
        action
    }

    pub(super) fn form(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let draft = self.draft.as_mut()?;
        let input = |ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, limit| {
            settings_control_row(ui, label, 90.0, |ui| {
                ui.add_sized(
                    [ui.available_width(), 26.0],
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .char_limit(limit),
                )
            });
        };
        input(ui, "插件 ID", &mut draft.id, "例如 xiaoming.payday", 64);
        settings_hint(
            ui,
            "用英文句點分隔，每段以小寫英文字母開頭，只能用小寫字母、數字和連字元，最多 64 個字元。",
        );
        let id = draft.id.trim();
        let id_error = template_id_error(id);
        if let Some(message) = id_error.filter(|_| !id.is_empty()) {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        input(ui, "外掛名稱", &mut draft.name, "例如 我的發薪倒計時", 80);
        input(ui, "作者名稱", &mut draft.author, "你的名字或暱稱", 80);
        let ready =
            id_error.is_none() && !draft.name.trim().is_empty() && !draft.author.trim().is_empty();
        self.show_notice(ui);
        let (back, create) = ui
            .horizontal_wrapped(|ui| {
                let back = ui.button("返回").clicked();
                let create = ui
                    .add_enabled(ready, egui::Button::new("選擇位置並建立…"))
                    .clicked();
                (back, create)
            })
            .inner;
        if back {
            self.draft = None;
            self.notice = None;
            ui.ctx().request_repaint();
        }
        create.then_some(Action::Create)
    }

    pub(super) fn run(&mut self, action: Action) {
        match action {
            Action::Create => {
                let Some(draft) = self.draft.as_ref() else {
                    return;
                };
                if let Some(message) = template_id_error(draft.id.trim()) {
                    self.notice = Some(Notice::Error(message.into()));
                    return;
                }
                match crate::system::pick_folder_for("選擇外掛模板的儲存位置") {
                    Ok(Some(parent)) => match market::create_template(
                        &parent,
                        draft.id.trim(),
                        draft.name.trim(),
                        draft.author.trim(),
                    ) {
                        Ok(manifest) => {
                            self.draft = None;
                            self.notice = Some(Notice::Created(manifest));
                        }
                        Err(error) => self.notice = Some(Notice::Error(error.to_string())),
                    },
                    Ok(None) => {}
                    Err(error) => self.notice = Some(Notice::Error(error.to_string())),
                }
            }
            Action::Validate => {
                match crate::system::pick_files_for("選擇要校驗的 plugin.json", false) {
                    Ok(files) => {
                        if let Some(path) = files.first() {
                            self.notice = Some(match market::validate_project(path) {
                                Ok(message) => Notice::Valid(message),
                                Err(error) => Notice::Error(format!("校驗失敗：{error}")),
                            });
                        }
                    }
                    Err(error) => self.notice = Some(Notice::Error(error.to_string())),
                }
            }
        }
    }

    fn show_notice(&mut self, ui: &mut egui::Ui) {
        match self.notice.as_ref() {
            Some(Notice::Created(manifest)) => {
                ui.label("已建立外掛模板");
                settings_hint(ui, &manifest.display().to_string());
                if let Some(directory) = manifest.parent() {
                    if ui.button("開啟目錄").clicked() {
                        let mut explorer = std::process::Command::new("explorer.exe");
                        explorer.arg(directory);
                        if let Err(error) = crate::child_process::spawn(&mut explorer) {
                            self.notice = Some(Notice::Error(format!("無法開啟目錄：{error}")));
                        }
                    }
                }
            }
            Some(Notice::Valid(message)) => {
                ui.label(message);
            }
            Some(Notice::Error(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        }
    }
}
