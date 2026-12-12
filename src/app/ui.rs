use eframe::egui;

use crate::i18n::{Language, tr};
use crate::network::{IcsMode, NetworkAdapter};

use super::NetSwitch;

const ACCENT_GREEN: egui::Color32 = egui::Color32::from_rgb(90, 180, 130);
const ACCENT_BLUE: egui::Color32 = egui::Color32::from_rgb(100, 160, 220);
const ACCENT_YELLOW: egui::Color32 = egui::Color32::from_rgb(225, 170, 80);
const ACCENT_RED: egui::Color32 = egui::Color32::from_rgb(225, 105, 105);

const COLUMN_WIDTH: f32 = 440.0;
const CARD_MARGIN: i8 = 12;
const FOOTER_HEIGHT: f32 = 48.0;

#[derive(Default)]
struct Actions {
    toggle_settings: bool,
    roles_changed: bool,
    refresh_adapters: bool,
    refresh_ics: bool,
    switch_request: Option<IcsMode>,
    elevate: bool,
    new_language: Option<Language>,
}

impl eframe::App for NetSwitch {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            let lang = self.language();
            let mut actions = Actions::default();

            draw_header(self, ui, lang, &mut actions);

            let region = (ui.available_height() - FOOTER_HEIGHT).max(0.0);
            let previous = if self.settings_open {
                self.settings_content_height
            } else {
                self.main_content_height
            };
            let top = ((region - previous) * 0.5).max(0.0);

            ui.add_space(top);

            let start = ui.cursor().top();

            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height((region - top).max(0.0))
                .show(ui, |ui| {
                    if self.settings_open {
                        draw_settings(self, ui, lang, &mut actions);
                    } else {
                        draw_main(self, ui, lang, &mut actions);
                    }
                });

            let used = (ui.min_rect().bottom() - start).max(0.0);

            if self.settings_open {
                self.settings_content_height = used;
            } else {
                self.main_content_height = used;
            }

            ui.add_space((region - top - used).max(0.0));

            ui.separator();
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("NetSwitch · 0.1.0")
                        .size(10.0)
                        .color(ui.visuals().weak_text_color()),
                );
            });
            ui.add_space(4.0);

            apply_actions(self, ui, lang, actions);
        });
    }
}

fn draw_header(app: &NetSwitch, ui: &mut egui::Ui, lang: Language, actions: &mut Actions) {
    ui.add_space(16.0);

    ui.vertical_centered(|ui| {
        ui.heading(egui::RichText::new("NetSwitch").size(28.0).strong());

        ui.add_space(2.0);

        ui.label(
            egui::RichText::new(tr(
                lang,
                "Network connection management",
                "Управление сетевыми подключениями",
            ))
            .size(12.0)
            .color(ui.visuals().weak_text_color()),
        );

        ui.add_space(10.0);

        let label = if app.settings_open {
            tr(lang, "Done", "Готово")
        } else {
            tr(lang, "Settings", "Настройки")
        };

        if ui.button(label).clicked() {
            actions.toggle_settings = true;
        }
    });

    ui.add_space(10.0);
    ui.separator();
}

fn draw_main(app: &mut NetSwitch, ui: &mut egui::Ui, lang: Language, actions: &mut Actions) {
    column(ui, |ui| {
        ui.add_space(6.0);

        if !app.elevated {
            elevation_card(ui, lang, actions);
            ui.add_space(14.0);
        }

        draw_connection_overview(app, ui, lang);
        ui.add_space(14.0);

        draw_status_card(app, ui, lang, actions);
        ui.add_space(16.0);

        let vpn_ready = role_ready(&app.adapters, app.roles.vpn_guid.as_deref());
        let home_ready = role_ready(&app.adapters, app.roles.home_guid.as_deref());
        let target_ready = role_ready(&app.adapters, app.roles.target_guid.as_deref());
        let can_switch = vpn_ready && home_ready && target_ready && app.elevated;

        let mode = app.current_mode();
        let button_width = COLUMN_WIDTH - 2.0 * CARD_MARGIN as f32;

        if ui
            .add_enabled(
                can_switch && mode != IcsMode::Vpn,
                egui::Button::new(tr(
                    lang,
                    "Switch to VPN",
                    "Переключить на VPN",
                ))
                .min_size(egui::vec2(button_width, 40.0)),
            )
            .clicked()
        {
            actions.switch_request = Some(IcsMode::Vpn);
        }

        ui.add_space(8.0);

        if ui
            .add_enabled(
                can_switch && mode != IcsMode::Direct,
                egui::Button::new(tr(
                    lang,
                    "Switch to home network",
                    "Переключить на домашнюю сеть",
                ))
                .min_size(egui::vec2(button_width, 40.0)),
            )
            .clicked()
        {
            actions.switch_request = Some(IcsMode::Direct);
        }

        if !can_switch {
            ui.add_space(10.0);

            let hint = if !app.elevated {
                tr(
                    lang,
                    "Run the program as administrator to switch.",
                    "Для переключения запустите программу от имени администратора.",
                )
            } else if !(vpn_ready && home_ready && target_ready) {
                tr(
                    lang,
                    "Assign all three existing adapters in Settings.",
                    "Назначьте все три существующих адаптера во вкладке «Настройки».",
                )
            } else {
                ""
            };

            if !hint.is_empty() {
                ui.label(
                    egui::RichText::new(hint)
                        .size(11.0)
                        .color(ui.visuals().weak_text_color()),
                );
            }
        }

        if let Some(error) = &app.action_error {
            ui.add_space(10.0);
            ui.colored_label(ACCENT_RED, error);
        }

        if let Some(status) = &app.action_status {
            ui.add_space(10.0);
            ui.colored_label(ACCENT_GREEN, status);
        }

        ui.add_space(6.0);
    });
}

fn draw_settings(app: &mut NetSwitch, ui: &mut egui::Ui, lang: Language, actions: &mut Actions) {
    column(ui, |ui| {
        ui.add_space(6.0);

        ui.heading(
            egui::RichText::new(tr(lang, "Connection setup", "Настройка подключений"))
                .size(18.0),
        );

        ui.add_space(4.0);

        ui.label(
            egui::RichText::new(tr(
                lang,
                "Assign adapters to the three roles. An adapter can only be used once.",
                "Назначьте адаптеры на три роли. Один адаптер нельзя использовать дважды.",
            ))
            .size(11.0)
            .color(ui.visuals().weak_text_color()),
        );

        ui.add_space(14.0);

        card(ui, |ui| {
            ui.label(
                egui::RichText::new(tr(
                    lang,
                    "INTERFACE LANGUAGE",
                    "ЯЗЫК ИНТЕРФЕЙСА",
                ))
                .size(11.0)
                .strong()
                .color(ui.visuals().weak_text_color()),
            );

            ui.add_space(8.0);

            if let Some(language) = language_selector(ui, lang) {
                actions.new_language = Some(language);
            }
        });

        ui.add_space(12.0);

        if let Some(error) = &app.adapters_error {
            ui.colored_label(
                ACCENT_RED,
                format!(
                    "{} {error}",
                    tr(
                        lang,
                        "Failed to load adapters:",
                        "Не удалось загрузить адаптеры:",
                    )
                ),
            );
            ui.add_space(10.0);
        }

        if role_card(
            ui,
            lang,
            "role-vpn",
            tr(lang, "VPN CONNECTION", "VPN-ПОДКЛЮЧЕНИЕ"),
            &mut app.roles.vpn_guid,
            &app.adapters,
            [
                app.roles.home_guid.as_deref(),
                app.roles.target_guid.as_deref(),
            ],
        ) {
            actions.roles_changed = true;
        }

        ui.add_space(10.0);

        if role_card(
            ui,
            lang,
            "role-home",
            tr(lang, "HOME NETWORK", "ДОМАШНЯЯ СЕТЬ"),
            &mut app.roles.home_guid,
            &app.adapters,
            [
                app.roles.vpn_guid.as_deref(),
                app.roles.target_guid.as_deref(),
            ],
        ) {
            actions.roles_changed = true;
        }

        ui.add_space(10.0);

        if role_card(
            ui,
            lang,
            "role-target",
            tr(lang, "TARGET ADAPTER", "ЦЕЛЕВОЙ АДАПТЕР"),
            &mut app.roles.target_guid,
            &app.adapters,
            [
                app.roles.vpn_guid.as_deref(),
                app.roles.home_guid.as_deref(),
            ],
        ) {
            actions.roles_changed = true;
        }

        ui.add_space(12.0);

        if ui
            .add_sized(
                [180.0, 32.0],
                egui::Button::new(tr(lang, "Refresh list", "Обновить список")),
            )
            .clicked()
        {
            actions.refresh_adapters = true;
        }

        if !app.warnings.is_empty() {
            ui.add_space(12.0);

            card_filled(ui, |ui| {
                for warning in &app.warnings {
                    ui.colored_label(ACCENT_YELLOW, warning);
                }
            });
        }

        if let Some(error) = &app.config_error {
            ui.add_space(10.0);
            ui.colored_label(
                ACCENT_RED,
                format!("{} {error}", tr(lang, "Configuration:", "Конфигурация:")),
            );
        } else if let Some(status) = &app.config_status {
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(status)
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
            );
        }

        ui.add_space(6.0);
    });
}

fn apply_actions(app: &mut NetSwitch, ui: &egui::Ui, lang: Language, actions: Actions) {
    if actions.toggle_settings {
        app.settings_open = !app.settings_open;
    }

    if actions.refresh_adapters {
        app.reload_adapters();
    }

    if actions.roles_changed {
        app.validate_roles();
        app.save_roles();
    }

    if actions.refresh_ics {
        app.reload_ics();
    }

    if let Some(mode) = actions.switch_request {
        app.apply_mode(mode);
    }

    if let Some(language) = actions.new_language
        && app.roles.language != language
    {
        app.roles.language = language;
        app.action_error = None;
        app.action_status = None;
        app.validate_roles();
        app.save_roles();
        app.reload_ics();
    }

    if actions.elevate {
        match crate::elevation::relaunch_elevated(lang) {
            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => app.action_error = Some(error),
        }
    }
}

fn elevation_card(ui: &mut egui::Ui, lang: Language, actions: &mut Actions) {
    card_filled(ui, |ui| {
        ui.colored_label(
            ACCENT_YELLOW,
            tr(
                lang,
                "Running without administrator rights: \
                 sharing management is unavailable.",
                "Программа запущена без прав администратора: \
                 управление общим доступом недоступно.",
            ),
        );

        ui.add_space(8.0);

        if ui
            .button(tr(
                lang,
                "Run as administrator",
                "Запустить от имени администратора",
            ))
            .clicked()
        {
            actions.elevate = true;
        }
    });
}

fn draw_status_card(
    app: &NetSwitch,
    ui: &mut egui::Ui,
    lang: Language,
    actions: &mut Actions,
) {
    card(ui, |ui| {
        let (ics_text, ics_color) = if !app.elevated {
            (tr(lang, "no permission", "нет прав"), ACCENT_YELLOW)
        } else {
            match &app.ics_state {
                Some(state) if state.enabled => (tr(lang, "enabled", "включён"), ACCENT_GREEN),
                Some(_) => (
                    tr(lang, "disabled", "выключен"),
                    ui.visuals().weak_text_color(),
                ),
                None => (tr(lang, "unavailable", "недоступен"), ACCENT_RED),
            }
        };

        ui.label(
            egui::RichText::new(format!("{} {}", tr(lang, "ICS:", "ICS:"), ics_text))
                .strong()
                .color(ics_color),
        );

        ui.add_space(4.0);

        let mode = app.current_mode();
        let mode_color = match mode {
            IcsMode::Vpn => ACCENT_GREEN,
            IcsMode::Direct => ACCENT_BLUE,
            IcsMode::Unknown => ACCENT_YELLOW,
        };

        ui.label(
            egui::RichText::new(format!("{} {}", tr(lang, "Mode:", "Режим:"), mode.as_str()))
                .strong()
                .color(mode_color),
        );

        if let Some(error) = &app.ics_error {
            ui.add_space(6.0);
            ui.colored_label(
                ACCENT_RED,
                format!(
                    "{} {error}",
                    tr(
                        lang,
                        "Failed to read ICS state:",
                        "Не удалось прочитать состояние ICS:",
                    )
                ),
            );
        }

        ui.add_space(10.0);

        if ui.button(tr(lang, "Refresh", "Обновить")).clicked() {
            actions.refresh_ics = true;
        }
    });
}

fn draw_connection_overview(app: &NetSwitch, ui: &mut egui::Ui, lang: Language) {
    let (source, target) = match &app.ics_state {
        Some(state) if state.enabled => (
            state
                .public_connection
                .as_ref()
                .map(|connection| connection.name.clone()),
            state
                .private_connection
                .as_ref()
                .map(|connection| connection.name.clone()),
        ),
        _ => (
            Some(tr(lang, "Inactive", "Не активно").to_owned()),
            app.roles
                .target_guid
                .as_deref()
                .and_then(|guid| {
                    app.adapters
                        .iter()
                        .find(|adapter| adapter.guid == guid)
                })
                .map(|adapter| adapter.name.clone()),
        ),
    };

    let source = source.unwrap_or_else(|| tr(lang, "Not selected", "Не выбран").to_owned());
    let target = target.unwrap_or_else(|| tr(lang, "Not selected", "Не выбран").to_owned());

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            ui.set_width(COLUMN_WIDTH - 40.0);

            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(tr(
                        lang,
                        "INTERNET SOURCE",
                        "ИСТОЧНИК ИНТЕРНЕТА",
                    ))
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
                );

                ui.add_space(6.0);

                ui.heading(egui::RichText::new(source).size(22.0));

                draw_arrow(ui);

                ui.label(
                    egui::RichText::new(tr(
                        lang,
                        "TARGET ADAPTER",
                        "ЦЕЛЕВОЙ АДАПТЕР",
                    ))
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
                );

                ui.add_space(6.0);

                ui.heading(egui::RichText::new(target).size(20.0));
            });
        });
}

fn draw_arrow(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 44.0), egui::Sense::hover());

    let painter = ui.painter();
    let center_x = rect.center().x;

    let top = egui::pos2(center_x, rect.top() + 5.0);
    let bottom = egui::pos2(center_x, rect.bottom() - 7.0);

    let color = ui.visuals().widgets.inactive.fg_stroke.color;

    painter.line_segment([top, bottom], egui::Stroke::new(2.0, color));

    painter.line_segment(
        [egui::pos2(center_x - 6.0, bottom.y - 7.0), bottom],
        egui::Stroke::new(2.0, color),
    );

    painter.line_segment(
        [egui::pos2(center_x + 6.0, bottom.y - 7.0), bottom],
        egui::Stroke::new(2.0, color),
    );
}

fn column(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let left = ((ui.available_width() - COLUMN_WIDTH) * 0.5).max(0.0);
    let height = ui.available_height();
    let height = if height.is_finite() { height } else { 0.0 };

    ui.horizontal_top(|ui| {
        ui.add_space(left);

        ui.allocate_ui_with_layout(
            egui::vec2(COLUMN_WIDTH, height),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_width(COLUMN_WIDTH);
                add(ui);
            },
        );
    });
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(CARD_MARGIN))
        .show(ui, |ui| {
            ui.set_width(COLUMN_WIDTH - 2.0 * CARD_MARGIN as f32);
            ui.vertical_centered(|ui| add(ui));
        });
}

fn card_filled(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style())
        .fill(egui::Color32::from_rgba_unmultiplied(225, 170, 80, 18))
        .inner_margin(egui::Margin::same(CARD_MARGIN))
        .show(ui, |ui| {
            ui.set_width(COLUMN_WIDTH - 2.0 * CARD_MARGIN as f32);
            ui.vertical_centered(|ui| add(ui));
        });
}

fn language_selector(ui: &mut egui::Ui, current: Language) -> Option<Language> {
    let mut selected = current;

    egui::ComboBox::from_id_salt("language-selector")
        .selected_text(current.label())
        .width(200.0)
        .show_ui(ui, |ui| {
            for language in Language::ALL {
                ui.selectable_value(&mut selected, language, language.label());
            }
        });

    (selected != current).then_some(selected)
}

fn role_card(
    ui: &mut egui::Ui,
    lang: Language,
    id: &str,
    title: &str,
    value: &mut Option<String>,
    adapters: &[NetworkAdapter],
    blocked: [Option<&str>; 2],
) -> bool {
    let mut changed = false;

    let inner_width = COLUMN_WIDTH - 2.0 * CARD_MARGIN as f32;

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(CARD_MARGIN))
        .show(ui, |ui| {
            ui.set_width(inner_width);

            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(11.0)
                        .strong()
                        .color(ui.visuals().weak_text_color()),
                );

                ui.add_space(6.0);

                let selected_text = match value
                    .as_deref()
                    .and_then(|guid| adapters.iter().find(|adapter| adapter.guid == guid))
                {
                    Some(adapter) => adapter.name.clone(),
                    None if value.is_some() => tr(
                        lang,
                        "Configured adapter not found",
                        "Настроенный адаптер не найден",
                    )
                    .to_owned(),
                    None => tr(lang, "Not selected", "Не выбран").to_owned(),
                };

                let mut new_value = value.clone();

                egui::ComboBox::from_id_salt(id)
                    .selected_text(selected_text)
                    .width(inner_width)
                    .show_ui(ui, |ui| {
                        ui.set_min_width(280.0);

                        ui.selectable_value(
                            &mut new_value,
                            None,
                            tr(lang, "Not selected", "Не выбран"),
                        );

                        for adapter in adapters {
                            if adapter.guid.is_empty()
                                || blocked.contains(&Some(adapter.guid.as_str()))
                            {
                                continue;
                            }

                            let label = format!(
                                "{}\n{} · {}",
                                adapter.name,
                                adapter.description,
                                adapter.status.as_str()
                            );

                            ui.selectable_value(
                                &mut new_value,
                                Some(adapter.guid.clone()),
                                egui::RichText::new(label).size(12.0),
                            );
                        }
                    });

                if new_value != *value {
                    *value = new_value;
                    changed = true;
                }

                if value
                    .as_deref()
                    .is_some_and(|guid| !adapters.iter().any(|adapter| adapter.guid == guid))
                {
                    ui.add_space(4.0);
                    ui.colored_label(
                        ACCENT_YELLOW,
                        tr(
                            lang,
                            "The configured adapter was not found. Choose another.",
                            "Адаптер из конфигурации не найден. Выберите другой.",
                        ),
                    );
                }
            });
        });

    changed
}

fn role_ready(adapters: &[NetworkAdapter], guid: Option<&str>) -> bool {
    guid.is_some_and(|guid| adapters.iter().any(|adapter| adapter.guid == guid))
}
