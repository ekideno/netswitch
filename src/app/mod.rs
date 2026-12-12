mod ui;

use std::time::{Duration, Instant};

use crate::config::Config;
use crate::i18n::{Language, tr};
use crate::network::{
    AdapterRef, AdapterStats, IcsMode, IcsState, NetworkAdapter, list_adapters, read_ics_state,
    read_stats, switch_ics,
};

/// How often the traffic counters are sampled.
const STATS_INTERVAL: Duration = Duration::from_secs(1);

/// The latest traffic sample together with the rate derived from the previous
/// one.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TrafficStats {
    pub(crate) current: AdapterStats,
    pub(crate) received_per_sec: f64,
    pub(crate) sent_per_sec: f64,
    sampled_at: Instant,
}

impl TrafficStats {
    fn update(previous: Option<Self>, current: AdapterStats, now: Instant) -> Self {
        let (received_per_sec, sent_per_sec) = previous
            .map(|previous| {
                let elapsed = now.duration_since(previous.sampled_at).as_secs_f64();

                if elapsed <= 0.0 {
                    return (0.0, 0.0);
                }

                let received = current
                    .received_bytes
                    .saturating_sub(previous.current.received_bytes);
                let sent = current
                    .sent_bytes
                    .saturating_sub(previous.current.sent_bytes);

                (received as f64 / elapsed, sent as f64 / elapsed)
            })
            .unwrap_or((0.0, 0.0));

        Self {
            current,
            received_per_sec,
            sent_per_sec,
            sampled_at: now,
        }
    }
}

#[derive(Default)]
pub struct NetSwitch {
    pub(crate) adapters: Vec<NetworkAdapter>,
    pub(crate) roles: Config,
    pub(crate) settings_open: bool,
    pub(crate) elevated: bool,

    pub(crate) adapters_error: Option<String>,
    pub(crate) config_error: Option<String>,
    pub(crate) config_status: Option<String>,
    pub(crate) warnings: Vec<String>,

    pub(crate) ics_state: Option<IcsState>,
    pub(crate) ics_error: Option<String>,

    pub(crate) action_error: Option<String>,

    pub(crate) stats: Option<TrafficStats>,
    pub(crate) stats_error: Option<String>,
    stats_polled_at: Option<Instant>,
    stats_source: Option<String>,
}

impl NetSwitch {
    pub fn new() -> Self {
        let mut app = Self {
            elevated: crate::elevation::is_elevated(),
            ..Self::default()
        };

        match Config::load() {
            Ok(config) => app.roles = config,
            Err(error) => {
                app.roles = Config::default();
                app.config_error = Some(error);
            }
        }

        app.reload_adapters();
        app.reload_ics();

        app
    }

    pub(crate) fn reload_adapters(&mut self) {
        match list_adapters() {
            Ok(adapters) => {
                self.adapters = adapters;
                self.adapters_error = None;
            }
            Err(error) => {
                self.adapters_error = Some(error);
            }
        }

        self.validate_roles();
    }

    pub(crate) fn reload_ics(&mut self) {
        if !self.elevated {
            self.ics_state = None;
            self.ics_error = None;
            return;
        }

        match read_ics_state(self.language()) {
            Ok(state) => {
                self.ics_state = Some(state);
                self.ics_error = None;
            }
            Err(error) => {
                self.ics_state = None;
                self.ics_error = Some(error);
            }
        }
    }

    pub(crate) fn language(&self) -> Language {
        self.roles.language
    }

    pub(crate) fn validate_roles(&mut self) {
        let lang = self.language();
        let roles = [
            (tr(lang, "VPN", "VPN"), self.roles.vpn_guid.as_deref()),
            (
                tr(lang, "Home network", "Домашняя сеть"),
                self.roles.home_guid.as_deref(),
            ),
            (
                tr(lang, "Target adapter", "Целевой адаптер"),
                self.roles.target_guid.as_deref(),
            ),
        ];

        let mut warnings = Vec::new();

        for (label, guid) in roles {
            let Some(guid) = guid else {
                continue;
            };

            if !self.adapters.iter().any(|adapter| adapter.guid == guid) {
                warnings.push(match lang {
                    Language::English => format!(
                        "{label}: the configured adapter {guid} no longer exists. \
                         Choose another adapter."
                    ),
                    Language::Russian => format!(
                        "{label}: настроенный адаптер {guid} больше не существует. \
                         Выберите другой адаптер."
                    ),
                });
            }
        }

        for (index, (label, guid)) in roles.iter().enumerate() {
            let Some(guid) = guid else {
                continue;
            };

            for (other_label, other_guid) in roles.iter().skip(index + 1) {
                if let Some(other_guid) = other_guid
                    && guid == other_guid
                {
                    warnings.push(match lang {
                        Language::English => format!(
                            "The same adapter is assigned to the roles \"{label}\" \
                             and \"{other_label}\"."
                        ),
                        Language::Russian => format!(
                            "Один и тот же адаптер назначен на роли «{label}» и «{other_label}»."
                        ),
                    });
                }
            }
        }

        self.warnings = warnings;
    }

    pub(crate) fn save_roles(&mut self) {
        match self.roles.save() {
            Ok(()) => {
                self.config_error = None;
                self.config_status = Some(
                    tr(
                        self.language(),
                        "Configuration saved",
                        "Конфигурация сохранена",
                    )
                    .to_owned(),
                );
            }
            Err(error) => {
                self.config_status = None;
                self.config_error = Some(error);
            }
        }
    }

    pub(crate) fn apply_mode(&mut self, mode: IcsMode) {
        self.action_error = None;

        let lang = self.language();

        let source_guid = match mode {
            IcsMode::Vpn => self.roles.vpn_guid.clone(),
            IcsMode::Direct => self.roles.home_guid.clone(),
            IcsMode::Unknown => {
                self.action_error = Some(
                    tr(
                        lang,
                        "No switching mode selected",
                        "Не выбран режим переключения",
                    )
                    .to_owned(),
                );
                return;
            }
        };

        let Some(source_guid) = source_guid else {
            self.action_error = Some(
                tr(
                    lang,
                    "Assign a source adapter first",
                    "Сначала назначьте исходный адаптер",
                )
                .to_owned(),
            );
            return;
        };

        let Some(target_guid) = self.roles.target_guid.clone() else {
            self.action_error = Some(
                tr(
                    lang,
                    "Assign a target adapter first",
                    "Сначала назначьте целевой адаптер",
                )
                .to_owned(),
            );
            return;
        };

        if !self.adapter_exists(&source_guid) || !self.adapter_exists(&target_guid) {
            // The list is loaded once at startup. Refresh it so adapters that
            // were connected (for example a VPN) after launch are picked up
            // before reporting them as missing.
            self.reload_adapters();
        }

        if !self.adapter_exists(&source_guid) {
            self.action_error = Some(
                tr(
                    lang,
                    "Source adapter not found among available adapters",
                    "Исходный адаптер не найден среди доступных",
                )
                .to_owned(),
            );
            return;
        }

        if !self.adapter_exists(&target_guid) {
            self.action_error = Some(
                tr(
                    lang,
                    "Target adapter not found among available adapters",
                    "Целевой адаптер не найден среди доступных",
                )
                .to_owned(),
            );
            return;
        }

        // ICS identifies virtual adapters (VPN, RAS, tunnels) by a connection
        // GUID that can differ from the WMI `InterfaceGuid`, so the connection
        // name is passed along as a fallback.
        let source_name = self.adapter_name(&source_guid);
        let target_name = self.adapter_name(&target_guid);

        let source = AdapterRef {
            guid: Some(source_guid.as_str()),
            name: source_name.as_deref(),
        };
        let target = AdapterRef {
            guid: Some(target_guid.as_str()),
            name: target_name.as_deref(),
        };

        match switch_ics(source, target, lang) {
            Ok(state) => {
                self.ics_state = Some(state);
                self.ics_error = None;
            }
            Err(error) => {
                self.action_error = Some(error);
                self.reload_ics();
            }
        }
    }

    pub(crate) fn current_mode(&self) -> IcsMode {
        let Some(state) = self.ics_state.as_ref() else {
            return IcsMode::Unknown;
        };

        state.mode(
            self.adapter_ref(&self.roles.vpn_guid),
            self.adapter_ref(&self.roles.home_guid),
            self.adapter_ref(&self.roles.target_guid),
        )
    }

    fn adapter_name(&self, guid: &str) -> Option<String> {
        self.adapters
            .iter()
            .find(|adapter| adapter.guid == guid)
            .map(|adapter| adapter.name.clone())
    }

    fn adapter_exists(&self, guid: &str) -> bool {
        self.adapters.iter().any(|adapter| adapter.guid == guid)
    }

    fn adapter_ref<'a>(&'a self, guid: &'a Option<String>) -> AdapterRef<'a> {
        let name = guid
            .as_deref()
            .and_then(|guid| self.adapters.iter().find(|adapter| adapter.guid == guid))
            .map(|adapter| adapter.name.as_str());

        AdapterRef {
            guid: guid.as_deref(),
            name,
        }
    }

    /// The adapter whose traffic is shown: the configured target, falling back
    /// to the current ICS private connection.
    pub(crate) fn stats_guid(&self) -> Option<&str> {
        if let Some(guid) = self.roles.target_guid.as_deref() {
            return Some(guid);
        }

        self.ics_state
            .as_ref()
            .and_then(|state| state.private_connection.as_ref())
            .map(|connection| connection.guid.as_str())
            .filter(|guid| !guid.is_empty())
    }

    pub(crate) fn stats_due(&self) -> bool {
        self.stats_polled_at
            .is_none_or(|at| at.elapsed() >= STATS_INTERVAL)
    }

    /// Samples the target adapter counters and refreshes the derived rate.
    pub(crate) fn refresh_stats(&mut self) {
        let now = Instant::now();
        self.stats_polled_at = Some(now);

        let Some(guid) = self.stats_guid().map(str::to_owned) else {
            self.stats = None;
            self.stats_error = None;
            self.stats_source = None;
            return;
        };

        // A different adapter means its counters are unrelated to the previous
        // sample, so the rate must start over.
        if self.stats_source.as_deref() != Some(guid.as_str()) {
            self.stats = None;
            self.stats_source = Some(guid.clone());
        }

        match read_stats(&guid) {
            Ok(current) => {
                self.stats = Some(TrafficStats::update(self.stats, current, now));
                self.stats_error = None;
            }
            Err(error) => {
                self.stats = None;
                self.stats_error = Some(error);
            }
        }
    }
}
