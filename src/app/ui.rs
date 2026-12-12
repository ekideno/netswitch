use eframe::egui;

use crate::i18n::{Language, tr};
use crate::network::{IcsMode, NetworkAdapter};

use super::NetSwitch;

const ACCENT_GREEN: egui::Color32 = egui::Color32::from_rgb(90, 180, 130);
const ACCENT_BLUE: egui::Color32 = egui::Color32::from_rgb(100, 160, 220);
const ACCENT_YELLOW: egui::Color32 = egui::Color32::from_rgb(225, 170, 80);
const ACCENT_RED: egui::Color32 = egui::Color32::from_rgb(225, 105, 105);

impl eframe::App for NetSwitch {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let lang = self.language();

                    let mut toggle_settings = false;
                    let mut roles_changed = false;
                    let mut refresh_adapters = false;
                    let mut refresh_ics = false;
                    let mut switch_request = None;
                    let mut elevate = false;
                    let mut new_language = None;

                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        ui.heading(egui::RichText::new("NetSwitch").size(26.0).strong());

                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                let label = if self.settings_open {
                                    tr(lang, "Done", "Готово")
                                } else {
                                    tr(lang, "Settings", "Настройки")
                                };

                                if ui.button(label).clicked() {
                                    toggle_settings = true;
                                }

                                if let Some(language) = language_selector(ui, lang) {
                                    new_language = Some(language);
                                }
                            },
                        );
                    });

                    ui.label(
                        egui::RichText::new(tr(
                            lang,
                            "Network connection management",
                            "Управление сетевыми подключениями",
                        ))
                        .color(ui.visuals().weak_text_color())
                        .size(12.0),
                    );

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(12.0);

                    if !self.elevated {
                        egui::Frame::group(ui.style())
                            .fill(egui::Color32::from_rgba_unmultiplied(225, 170, 80, 18))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());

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

                                ui.add_space(6.0);

                                if ui
                                    .button(tr(
                                        lang,
                                        "Run as administrator",
                                        "Запустить от имени администратора",
                                    ))
                                    .clicked()
                                {
                                    elevate = true;
                                }
                            });

                        ui.add_space(12.0);
                    }

                    if self.settings_open {
                        ui.heading(egui::RichText::new(tr(
                            lang,
                            "Connection setup",
                            "Настройка подключений",
                        ))
                        .size(18.0));
                        ui.label(
                            egui::RichText::new(tr(
                                lang,
                                "Assign adapters to the three roles. \
                                 An adapter can only be used once.",
                                "Назначьте адаптеры на три роли. \
                                 Один адаптер нельзя использовать дважды.",
                            ))
                            .size(11.0)
                            .color(ui.visuals().weak_text_color()),
                        );

                        ui.add_space(8.0);

                        if let Some(error) = &self.adapters_error {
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
                            ui.add_space(6.0);
                        }

                        roles_changed |= role_card(
                            ui,
                            lang,
                            "role-vpn",
                            tr(lang, "VPN CONNECTION", "VPN-ПОДКЛЮЧЕНИЕ"),
                            &mut self.roles.vpn_guid,
                            &self.adapters,
                            [
                                self.roles.home_guid.as_deref(),
                                self.roles.target_guid.as_deref(),
                            ],
                        );

                        ui.add_space(8.0);

                        roles_changed |= role_card(
                            ui,
                            lang,
                            "role-home",
                            tr(lang, "HOME NETWORK", "ДОМАШНЯЯ СЕТЬ"),
                            &mut self.roles.home_guid,
                            &self.adapters,
                            [
                                self.roles.vpn_guid.as_deref(),
                                self.roles.target_guid.as_deref(),
                            ],
                        );

                        ui.add_space(8.0);

                        roles_changed |= role_card(
                            ui,
                            lang,
                            "role-target",
                            tr(lang, "TARGET ADAPTER", "ЦЕЛЕВОЙ АДАПТЕР"),
                            &mut self.roles.target_guid,
                            &self.adapters,
                            [
                                self.roles.vpn_guid.as_deref(),
                                self.roles.home_guid.as_deref(),
                            ],
                        );

                        ui.add_space(8.0);

                        if ui
                            .add_sized(
                                [160.0, 30.0],
                                egui::Button::new(tr(
                                    lang,
                                    "Refresh list",
                                    "Обновить список",
                                )),
                            )
                            .clicked()
                        {
                            refresh_adapters = true;
                        }

                        if !self.warnings.is_empty() {
                            ui.add_space(8.0);

                            egui::Frame::group(ui.style())
                                .fill(egui::Color32::from_rgba_unmultiplied(225, 170, 80, 18))
                                .show(ui, |ui| {
                                    for warning in &self.warnings {
                                        ui.colored_label(ACCENT_YELLOW, warning);
                                    }
                                });
                        }

                        if let Some(error) = &self.config_error {
                            ui.add_space(6.0);
                            ui.colored_label(
                                ACCENT_RED,
                                format!(
                                    "{} {error}",
                                    tr(lang, "Configuration:", "Конфигурация:")
                                ),
                            );
                        } else if let Some(status) = &self.config_status {
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new(status)
                                    .size(11.0)
                                    .color(ui.visuals().weak_text_color()),
                            );
                        }
                    } else {
                        draw_connection_overview(self, ui, lang);

                        let mode = self.current_mode();

                        ui.add_space(10.0);

                        ui.horizontal(|ui| {
                            ui.label(tr(lang, "ICS:", "ICS:"));

                            let (text, color) = if !self.elevated {
                                (tr(lang, "no permission", "нет прав"), ACCENT_YELLOW)
                            } else {
                                match &self.ics_state {
                                    Some(state) if state.enabled => {
                                        (tr(lang, "enabled", "включён"), ACCENT_GREEN)
                                    }
                                    Some(_) => (
                                        tr(lang, "disabled", "выключен"),
                                        ui.visuals().weak_text_color(),
                                    ),
                                    None => (tr(lang, "unavailable", "недоступен"), ACCENT_RED),
                                }
                            };

                            ui.label(egui::RichText::new(text).strong().color(color));

                            let mode_color = match mode {
                                IcsMode::Vpn => ACCENT_GREEN,
                                IcsMode::Direct => ACCENT_BLUE,
                                IcsMode::Unknown => ACCENT_YELLOW,
                            };

                            ui.separator();
                            ui.label(tr(lang, "Mode:", "Режим:"));
                            ui.label(
                                egui::RichText::new(mode.as_str())
                                    .strong()
                                    .color(mode_color),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(tr(lang, "Refresh", "Обновить"))
                                        .clicked()
                                    {
                                        refresh_ics = true;
                                    }
                                },
                            );
                        });

                        if let Some(error) = &self.ics_error {
                            ui.add_space(4.0);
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

                        ui.add_space(12.0);

                        let vpn_ready =
                            role_ready(&self.adapters, self.roles.vpn_guid.as_deref());
                        let home_ready =
                            role_ready(&self.adapters, self.roles.home_guid.as_deref());
                        let target_ready =
                            role_ready(&self.adapters, self.roles.target_guid.as_deref());
                        let can_switch = vpn_ready && home_ready && target_ready && self.elevated;

                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    can_switch && mode != IcsMode::Vpn,
                                    egui::Button::new(tr(
                                        lang,
                                        "Switch to VPN",
                                        "Переключить на VPN",
                                    ))
                                    .min_size(egui::vec2(205.0, 38.0)),
                                )
                                .clicked()
                            {
                                switch_request = Some(IcsMode::Vpn);
                            }

                            if ui
                                .add_enabled(
                                    can_switch && mode != IcsMode::Direct,
                                    egui::Button::new(tr(
                                        lang,
                                        "Switch to home network",
                                        "Переключить на домашнюю сеть",
                                    ))
                                    .min_size(egui::vec2(205.0, 38.0)),
                                )
                                .clicked()
                            {
                                switch_request = Some(IcsMode::Direct);
                            }
                        });

                        if !can_switch {
                            ui.add_space(6.0);

                            let hint = if !self.elevated {
                                tr(
                                    lang,
                                    "Run the program as administrator to switch.",
                                    "Для переключения запустите программу от имени \
                                     администратора.",
                                )
                            } else if !(vpn_ready && home_ready && target_ready) {
                                tr(
                                    lang,
                                    "Assign all three existing adapters in Settings.",
                                    "Назначьте все три существующих адаптера во вкладке \
                                     «Настройки».",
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

                        if let Some(error) = &self.action_error {
                            ui.add_space(8.0);
                            ui.colored_label(ACCENT_RED, error);
                        }

                        if let Some(status) = &self.action_status {
                            ui.add_space(8.0);
                            ui.colored_label(ACCENT_GREEN, status);
                        }
                    }

                    ui.add_space(16.0);
                    ui.separator();
                    ui.add_space(6.0);

                    ui.label(
                        egui::RichText::new("NetSwitch · 0.1.0")
                            .size(10.0)
                            .color(ui.visuals().weak_text_color()),
                    );

                    ui.add_space(8.0);

                    if toggle_settings {
                        self.settings_open = !self.settings_open;
                    }

                    if refresh_adapters {
                        self.reload_adapters();
                    }

                    if roles_changed {
                        self.validate_roles();
                        self.save_roles();
                    }

                    if refresh_ics {
                        self.reload_ics();
                    }

                    if let Some(mode) = switch_request {
                        self.apply_mode(mode);
                    }

                    if let Some(language) = new_language
                        && self.roles.language != language
                    {
                        self.roles.language = language;
                        self.action_error = None;
                        self.action_status = None;
                        self.validate_roles();
                        self.save_roles();
                        self.reload_ics();
                    }

                    if elevate {
                        match crate::elevation::relaunch_elevated(lang) {
                            Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(error) => self.action_error = Some(error),
                        }
                    }
                });
        });
    }
}

fn language_selector(ui: &mut egui::Ui, current: Language) -> Option<Language> {
    let mut selected = current;

    egui::ComboBox::from_id_salt("language-selector")
        .selected_text(current.label())
        .width(96.0)
        .show_ui(ui, |ui| {
            for language in Language::ALL {
                ui.selectable_value(&mut selected, language, language.label());
            }
        });

    (selected != current).then_some(selected)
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
            ui.set_width(ui.available_width());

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

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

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
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.set_min_width(280.0);

                    ui.selectable_value(
                        &mut new_value,
                        None,
                        tr(lang, "Not selected", "Не выбран"),
                    );

                    for adapter in adapters {
                        if adapter.guid.is_empty() || blocked.contains(&Some(adapter.guid.as_str()))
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

            if let Some(adapter) = value
                .as_deref()
                .and_then(|guid| adapters.iter().find(|adapter| adapter.guid == guid))
            {
                ui.add_space(4.0);

                ui.label(
                    egui::RichText::new(format!(
                        "{} · {}",
                        adapter.description,
                        adapter.status.as_str()
                    ))
                    .size(11.0)
                    .color(ui.visuals().weak_text_color()),
                );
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

    changed
}

fn role_ready(adapters: &[NetworkAdapter], guid: Option<&str>) -> bool {
    guid.is_some_and(|guid| adapters.iter().any(|adapter| adapter.guid == guid))
}
