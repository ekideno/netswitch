use eframe::egui;

use crate::i18n::{Language, tr};
use crate::network::{IcsMode, NetworkAdapter};

use super::NetSwitch;

const ACCENT_YELLOW: egui::Color32 = egui::Color32::from_rgb(225, 170, 80);
const ACCENT_RED: egui::Color32 = egui::Color32::from_rgb(225, 105, 105);

const COLUMN_WIDTH: f32 = 336.0;
const CARD_MARGIN: i8 = 12;

const BYTE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

#[derive(Default)]
struct Actions {
    toggle_settings: bool,
    roles_changed: bool,
    refresh_adapters: bool,
    switch_request: Option<IcsMode>,
    elevate: bool,
    new_language: Option<Language>,
}

impl eframe::App for NetSwitch {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            let lang = self.language();
            let mut actions = Actions::default();

            let top = ui.cursor().top();

            draw_header(ui, lang);

            if self.settings_open {
                draw_settings(self, ui, lang, &mut actions);
            } else {
                poll_stats(self, ui.ctx());
                draw_main(self, ui, lang, &mut actions);
            }

            ui.add_space(8.0);

            ui.vertical_centered(|ui| {
                let label = if self.settings_open {
                    tr(lang, "Done", "Готово")
                } else {
                    tr(lang, "Settings", "Настройки")
                };

                if ui.button(label).clicked() {
                    actions.toggle_settings = true;
                }
            });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new("NetSwitch · 0.1.0")
                        .size(10.0)
                        .color(ui.visuals().weak_text_color()),
                );
            });
            ui.add_space(6.0);

            let used = ui.cursor().top() - top;
            let desired = (used + 16.0).round();
            let current = ui.ctx().input(|i| i.viewport_rect().height());

            if (desired - current).abs() > 2.0 {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        360.0, desired,
                    )));
            }

            apply_actions(self, ui, lang, actions);
        });
    }
}

fn draw_header(ui: &mut egui::Ui, lang: Language) {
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

        ui.add_space(10.0);

        draw_stats(app, ui, lang);

        if let Some(error) = &app.ics_error {
            ui.add_space(10.0);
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

        ui.add_space(20.0);

        let vpn_ready = role_ready(&app.adapters, app.roles.vpn_guid.as_deref());
        let home_ready = role_ready(&app.adapters, app.roles.home_guid.as_deref());
        let target_ready = role_ready(&app.adapters, app.roles.target_guid.as_deref());
        let can_switch = vpn_ready && home_ready && target_ready && app.elevated;

        let mode = app.current_mode();
        let button_width = COLUMN_WIDTH - 2.0 * CARD_MARGIN as f32;

        if ui
            .add_enabled(
                can_switch && mode != IcsMode::Vpn,
                egui::Button::new(tr(lang, "Switch to VPN", "Переключить на VPN"))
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

        ui.add_space(6.0);
    });
}

fn draw_settings(app: &mut NetSwitch, ui: &mut egui::Ui, lang: Language, actions: &mut Actions) {
    column(ui, |ui| {
        ui.add_space(6.0);

        ui.heading(
            egui::RichText::new(tr(lang, "Connection setup", "Настройка подключений")).size(18.0),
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
                egui::RichText::new(tr(lang, "INTERFACE LANGUAGE", "ЯЗЫК ИНТЕРФЕЙСА"))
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

    if let Some(mode) = actions.switch_request {
        app.apply_mode(mode);
    }

    if let Some(language) = actions.new_language
        && app.roles.language != language
    {
        app.roles.language = language;
        app.action_error = None;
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
                .and_then(|guid| app.adapters.iter().find(|adapter| adapter.guid == guid))
                .map(|adapter| adapter.name.clone()),
        ),
    };

    let source = source.unwrap_or_else(|| tr(lang, "Not selected", "Не выбран").to_owned());
    let target = target.unwrap_or_else(|| tr(lang, "Not selected", "Не выбран").to_owned());

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            let width = COLUMN_WIDTH - 40.0;
            ui.set_width(width);

            let arrow_width = 36.0;
            let gap = 8.0;
            let node_width = ((width - arrow_width - 2.0 * gap) / 2.0).max(0.0);

            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;

                endpoint(
                    ui,
                    tr(lang, "INTERNET SOURCE", "ИСТОЧНИК ИНТЕРНЕТА"),
                    &source,
                    node_width,
                );

                ui.add_space(gap);
                draw_arrow(ui);
                ui.add_space(gap);

                endpoint(
                    ui,
                    tr(lang, "TARGET ADAPTER", "ЦЕЛЕВОЙ АДАПТЕР"),
                    &target,
                    node_width,
                );
            });
        });
}

fn endpoint(ui: &mut egui::Ui, title: &str, value: &str, width: f32) {
    ui.vertical(|ui| {
        ui.set_width(width);

        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(10.0)
                    .color(ui.visuals().weak_text_color()),
            );

            ui.add_space(4.0);

            ui.add(
                egui::Label::new(egui::RichText::new(value).size(16.0).strong()).truncate(),
            );
        });
    });
}

fn draw_arrow(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 24.0), egui::Sense::hover());

    let painter = ui.painter();
    let center_y = rect.center().y;

    let left = egui::pos2(rect.left() + 4.0, center_y);
    let right = egui::pos2(rect.right() - 4.0, center_y);

    let color = ui.visuals().widgets.inactive.fg_stroke.color;

    painter.line_segment([left, right], egui::Stroke::new(2.0, color));

    painter.line_segment(
        [egui::pos2(right.x - 7.0, center_y - 6.0), right],
        egui::Stroke::new(2.0, color),
    );

    painter.line_segment(
        [egui::pos2(right.x - 7.0, center_y + 6.0), right],
        egui::Stroke::new(2.0, color),
    );
}

fn poll_stats(app: &mut NetSwitch, ctx: &egui::Context) {
    if app.stats_guid().is_none() {
        app.stats = None;
        app.stats_error = None;
        return;
    }

    if app.stats_due() {
        app.refresh_stats();
    }

    ctx.request_repaint_after(std::time::Duration::from_secs(1));
}

fn draw_stats(app: &NetSwitch, ui: &mut egui::Ui, lang: Language) {
    let has_target = app.roles.target_guid.is_some()
        || app
            .ics_state
            .as_ref()
            .and_then(|state| state.private_connection.as_ref())
            .is_some();

    if !has_target {
        return;
    }

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(20))
        .show(ui, |ui| {
            let width = COLUMN_WIDTH - 40.0;
            ui.set_width(width);

            ui.vertical_centered(|ui| {
                ui.label(
                    egui::RichText::new(tr(lang, "DATA TRANSFER", "ПЕРЕДАЧА ДАННЫХ"))
                        .size(11.0)
                        .color(ui.visuals().weak_text_color()),
                );
            });

            ui.add_space(10.0);

            if let Some(stats) = &app.stats {
                let half = (width - 12.0) / 2.0;

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    traffic_column(
                        ui,
                        half,
                        lang,
                        tr(lang, "Received", "Получено"),
                        stats.received_per_sec,
                        stats.current.received_bytes,
                    );

                    ui.add_space(12.0);

                    traffic_column(
                        ui,
                        half,
                        lang,
                        tr(lang, "Sent", "Отправлено"),
                        stats.sent_per_sec,
                        stats.current.sent_bytes,
                    );
                });
            } else if app.stats_error.is_some() {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(tr(
                            lang,
                            "Traffic statistics are unavailable.",
                            "Статистика передачи недоступна.",
                        ))
                        .size(11.0)
                        .color(ui.visuals().weak_text_color()),
                    );
                });
            } else {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(tr(lang, "Waiting for data…", "Ожидание данных…"))
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            }
        });
}

fn traffic_column(
    ui: &mut egui::Ui,
    width: f32,
    lang: Language,
    title: &str,
    per_sec: f64,
    total: u64,
) {
    ui.vertical(|ui| {
        ui.set_width(width);

        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(title)
                    .size(10.0)
                    .color(ui.visuals().weak_text_color()),
            );

            ui.add_space(3.0);

            ui.label(
                egui::RichText::new(format_rate(per_sec))
                    .size(17.0)
                    .strong(),
            );

            ui.add_space(2.0);

            ui.label(
                egui::RichText::new(format!(
                    "{} {}",
                    tr(lang, "total", "всего"),
                    format_bytes(total)
                ))
                .size(10.0)
                .color(ui.visuals().weak_text_color()),
            );
        });
    });
}

fn format_bytes(bytes: u64) -> String {
    format_byte_value(bytes as f64)
}

fn format_rate(bytes_per_sec: f64) -> String {
    format!("{}/s", format_byte_value(bytes_per_sec))
}

fn format_byte_value(mut value: f64) -> String {
    let mut unit = 0;

    while value >= 1024.0 && unit < BYTE_UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }

    if unit == 0 {
        format!("{value:.0} {}", BYTE_UNITS[unit])
    } else {
        format!("{value:.1} {}", BYTE_UNITS[unit])
    }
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
