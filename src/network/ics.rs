use windows::Win32::Foundation::{E_ACCESSDENIED, REGDB_E_CLASSNOTREG};
use windows::Win32::NetworkManagement::WindowsFirewall::{
    ICSSHARINGTYPE_PRIVATE, ICSSHARINGTYPE_PUBLIC, INetConnection, INetSharingManager,
    NetSharingManager, SHARINGCONNECTIONTYPE,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::Ole::IEnumVARIANT;
use windows::Win32::System::Variant::{
    VARIANT, VT_DISPATCH, VT_UNKNOWN, VariantClear, VariantInit,
};
use windows::core::Interface;

use crate::i18n::{Language, tr};

use super::com::ComGuard;
use super::normalize_guid;

/// The connection that provides internet access for ICS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IcsMode {
    Vpn,
    Direct,
    Unknown,
}

impl IcsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Vpn => "VPN",
            Self::Direct => "DIRECT",
            Self::Unknown => "UNKNOWN",
        }
    }
}

/// Identifies an adapter both by GUID and by its connection name.
///
/// For physical adapters the WMI `InterfaceGuid` and the ICS connection GUID
/// are the same, but virtual adapters (VPN, RAS, tunnels) can report different
/// GUIDs from `MSFT_NetAdapter` and `INetConnectionProps`. The connection name
/// is stable across both APIs, so it is used as a fallback when the GUID does
/// not match.
#[derive(Debug, Clone, Copy, Default)]
pub struct AdapterRef<'a> {
    pub guid: Option<&'a str>,
    pub name: Option<&'a str>,
}

impl AdapterRef<'_> {
    fn label(self) -> String {
        match (self.name, self.guid) {
            (Some(name), Some(guid)) => format!("«{name}» ({guid})"),
            (Some(name), None) => format!("«{name}»"),
            (None, Some(guid)) => guid.to_owned(),
            (None, None) => "неизвестный адаптер".to_owned(),
        }
    }

    fn same_as(self, other: Self) -> bool {
        if let (Some(left), Some(right)) = (self.guid, other.guid) {
            return normalize_guid(left) == normalize_guid(right);
        }

        matches!(
            (self.name, other.name),
            (Some(left), Some(right)) if left.eq_ignore_ascii_case(right)
        )
    }
}

/// A connection as reported by `INetSharingManager`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcsConnection {
    pub guid: String,
    pub name: String,
}

impl IcsConnection {
    /// Whether this connection corresponds to the given adapter. GUIDs are
    /// compared first; the name is only used when the GUID does not match.
    pub fn matches(&self, adapter: AdapterRef) -> bool {
        if adapter
            .guid
            .is_some_and(|guid| normalize_guid(guid) == normalize_guid(&self.guid))
        {
            return true;
        }

        adapter
            .name
            .is_some_and(|name| !name.is_empty() && self.name.eq_ignore_ascii_case(name))
    }
}

/// Current state of Internet Connection Sharing as exposed by
/// `INetSharingManager`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IcsState {
    pub enabled: bool,
    /// The current public (internet-facing) connection.
    pub public_connection: Option<IcsConnection>,
    /// The current private (shared) connection.
    pub private_connection: Option<IcsConnection>,
}

impl IcsState {
    /// Returns the mode only when the whole ICS configuration matches the
    /// selected roles: the expected public connection and the target adapter
    /// as the private connection.
    pub fn mode(&self, vpn: AdapterRef, home: AdapterRef, target: AdapterRef) -> IcsMode {
        if !self.enabled {
            return IcsMode::Unknown;
        }

        let Some(private) = &self.private_connection else {
            return IcsMode::Unknown;
        };

        if !private.matches(target) {
            return IcsMode::Unknown;
        }

        match &self.public_connection {
            Some(public) if public.matches(vpn) => IcsMode::Vpn,
            Some(public) if public.matches(home) => IcsMode::Direct,
            _ => IcsMode::Unknown,
        }
    }

    /// Verification helper used after a switch operation.
    fn matches(&self, source: AdapterRef, target: AdapterRef) -> bool {
        self.enabled
            && self
                .public_connection
                .as_ref()
                .is_some_and(|connection| connection.matches(source))
            && self
                .private_connection
                .as_ref()
                .is_some_and(|connection| connection.matches(target))
    }
}

/// Reads the current ICS configuration without changing it.
pub fn read_state(lang: Language) -> Result<IcsState, String> {
    let com = ComGuard::initialize()?;
    let result = (|| {
        let manager = create_manager(lang)?;
        read_state_with_manager(&manager, lang)
    })();

    drop(com);
    result
}

/// Switches ICS to `source -> target`:
///
/// * `source` becomes the public connection (internet);
/// * `target` becomes the private connection (shared LAN).
///
/// Existing sharing configurations are disabled first. The actual state is
/// read back and verified before returning success.
pub fn switch_to(source: AdapterRef, target: AdapterRef, lang: Language) -> Result<IcsState, String> {
    let com = ComGuard::initialize()?;
    let result = (|| {
        let manager = create_manager(lang)?;

        if source.same_as(target) {
            return Err(tr(
                lang,
                "The source and target adapters are the same",
                "Исходный и целевой адаптеры совпадают",
            )
            .to_owned());
        }

        let connections = collect_connections(&manager, lang)?;

        let source_entry = find_connection(&connections, source).ok_or_else(|| {
            format!(
                "{} {} {}. {}",
                tr(
                    lang,
                    "Source connection",
                    "Исходное подключение"
                ),
                source.label(),
                tr(lang, "was not found in the ICS list", "не найдено в списке ICS"),
                describe_connections(lang, &connections)
            )
        })?;
        let target_entry = find_connection(&connections, target).ok_or_else(|| {
            format!(
                "{} {} {}. {}",
                tr(
                    lang,
                    "Target connection",
                    "Целевое подключение"
                ),
                target.label(),
                tr(lang, "was not found in the ICS list", "не найдено в списке ICS"),
                describe_connections(lang, &connections)
            )
        })?;

        // ICS accepts exactly one public connection. Disable every currently
        // enabled configuration so that switching from VPN to Direct (and back)
        // does not leave a stale public/private pair behind.
        for connection in connections.iter().filter(|connection| connection.enabled) {
            let configuration = unsafe {
                manager.get_INetSharingConfigurationForINetConnection(&connection.connection)
            }
            .map_err(|error| configuration_error(lang, &connection.name, &error))?;

            unsafe { configuration.DisableSharing() }.map_err(|error| {
                sharing_error(
                    lang,
                    "disable sharing",
                    "отключить общий доступ",
                    &connection.name,
                    &error,
                )
            })?;
        }

        let public_configuration =
            unsafe { manager.get_INetSharingConfigurationForINetConnection(&source_entry.connection) }
                .map_err(|error| configuration_error(lang, &source_entry.name, &error))?;

        unsafe { public_configuration.EnableSharing(ICSSHARINGTYPE_PUBLIC) }.map_err(|error| {
            sharing_error(
                lang,
                "enable sharing",
                "включить общий доступ",
                &source_entry.name,
                &error,
            )
        })?;

        let private_configuration =
            unsafe { manager.get_INetSharingConfigurationForINetConnection(&target_entry.connection) }
                .map_err(|error| configuration_error(lang, &target_entry.name, &error))?;

        if let Err(error) = unsafe { private_configuration.EnableSharing(ICSSHARINGTYPE_PRIVATE) } {
            // Do not leave a public-only configuration behind when the private
            // side could not be enabled.
            let _ = unsafe { public_configuration.DisableSharing() };

            return Err(sharing_error(
                lang,
                "enable sharing",
                "включить общий доступ",
                &target_entry.name,
                &error,
            ));
        }

        let state = read_state_with_manager(&manager, lang)?;

        if !state.matches(source, target) {
            let public_name = state
                .public_connection
                .as_ref()
                .map(|connection| connection.name.as_str())
                .unwrap_or_else(|| tr(lang, "none", "нет"));
            let private_name = state
                .private_connection
                .as_ref()
                .map(|connection| connection.name.as_str())
                .unwrap_or_else(|| tr(lang, "none", "нет"));

            return Err(match lang {
                Language::English => format!(
                    "Windows did not apply the expected ICS state. \
                     Current: public = {public_name}, private = {private_name}"
                ),
                Language::Russian => format!(
                    "Windows не применил ожидаемое состояние ICS. \
                     Сейчас: public = {public_name}, private = {private_name}"
                ),
            });
        }

        Ok(state)
    })();

    drop(com);
    result
}

fn create_manager(lang: Language) -> Result<INetSharingManager, String> {
    unsafe { CoCreateInstance(&NetSharingManager, None, CLSCTX_INPROC_SERVER) }.map_err(|error| {
        if error.code() == REGDB_E_CLASSNOTREG {
            format!(
                "{} ({error})",
                tr(
                    lang,
                    "The Internet Connection Sharing component was not found. \
                     Enable it in \"Windows Features\" and restart NetSwitch.",
                    "Компонент «Общий доступ к подключению к Интернету» не найден. \
                     Включите его в «Компоненты Windows» и перезапустите NetSwitch."
                )
            )
        } else {
            format!(
                "{}: {error}",
                tr(
                    lang,
                    "Failed to create INetSharingManager",
                    "Не удалось создать INetSharingManager"
                )
            )
        }
    })
}

fn read_state_with_manager(
    manager: &INetSharingManager,
    lang: Language,
) -> Result<IcsState, String> {
    let connections = collect_connections(manager, lang)?;

    let mut public_connection = None;
    let mut private_connection = None;

    for connection in connections.iter().filter(|connection| connection.enabled) {
        match connection.sharing_type {
            Some(connection_type)
                if connection_type == ICSSHARINGTYPE_PUBLIC && public_connection.is_none() =>
            {
                public_connection = Some(connection.as_ics_connection());
            }
            Some(connection_type)
                if connection_type == ICSSHARINGTYPE_PRIVATE && private_connection.is_none() =>
            {
                private_connection = Some(connection.as_ics_connection());
            }
            _ => {}
        }
    }

    let enabled = public_connection.is_some() || private_connection.is_some();

    Ok(IcsState {
        enabled,
        public_connection,
        private_connection,
    })
}

#[derive(Debug)]
struct ConnectionEntry {
    connection: INetConnection,
    guid: String,
    name: String,
    enabled: bool,
    sharing_type: Option<SHARINGCONNECTIONTYPE>,
}

impl ConnectionEntry {
    fn as_ics_connection(&self) -> IcsConnection {
        IcsConnection {
            guid: self.guid.clone(),
            name: self.name.clone(),
        }
    }
}

fn collect_connections(
    manager: &INetSharingManager,
    lang: Language,
) -> Result<Vec<ConnectionEntry>, String> {
    let collection = unsafe { manager.EnumEveryConnection() }.map_err(|error| {
        format!(
            "{}: {error}",
            tr(
                lang,
                "Failed to enumerate ICS connections",
                "Не удалось перечислить подключения ICS"
            )
        )
    })?;

    let unknown = unsafe { collection._NewEnum() }.map_err(|error| {
        format!(
            "{}: {error}",
            tr(
                lang,
                "Failed to get the ICS enumerator",
                "Не удалось получить перечислитель ICS"
            )
        )
    })?;

    let enumerator: IEnumVARIANT = unknown.cast().map_err(|error| {
        format!(
            "{}: {error}",
            tr(
                lang,
                "Failed to convert the ICS enumerator",
                "Не удалось преобразовать перечислитель ICS"
            )
        )
    })?;

    let mut entries = Vec::new();

    loop {
        let mut variant = OwnedVariant(unsafe { VariantInit() });
        let mut fetched = 0u32;

        let result = unsafe { enumerator.Next(std::slice::from_mut(&mut variant.0), &mut fetched) };

        if result.is_err() {
            return Err(format!(
                "{}: {result}",
                tr(
                    lang,
                    "Error enumerating ICS connections",
                    "Ошибка перечисления подключений ICS"
                )
            ));
        }

        if fetched == 0 {
            break;
        }

        let value = unsafe { &variant.0.Anonymous.Anonymous };

        // `_NewEnum` may return either `VT_DISPATCH` or `VT_UNKNOWN` elements
        // depending on the Windows version and the provider.
        let connection = match value.vt {
            VT_DISPATCH => unsafe { value.Anonymous.pdispVal.as_ref() }
                .and_then(|dispatch| dispatch.cast::<INetConnection>().ok()),
            VT_UNKNOWN => unsafe { value.Anonymous.punkVal.as_ref() }
                .and_then(|unknown| unknown.cast::<INetConnection>().ok()),
            _ => None,
        };

        let Some(connection) = connection else {
            continue;
        };

        let properties = unsafe { manager.get_NetConnectionProps(&connection) }.map_err(|error| {
            format!(
                "{}: {error}",
                tr(
                    lang,
                    "Failed to read connection properties",
                    "Не удалось прочитать свойства подключения"
                )
            )
        })?;

        let guid = unsafe { properties.Guid() }
            .map(bstr_to_string)
            .map(|guid| normalize_guid(&guid))
            .unwrap_or_default();

        let name = unsafe { properties.Name() }
            .map(bstr_to_string)
            .unwrap_or_default();

        // Some connections (loopback, filter drivers, etc.) do not implement
        // sharing. They are irrelevant for ICS and must not abort enumeration.
        let (enabled, sharing_type) =
            match unsafe { manager.get_INetSharingConfigurationForINetConnection(&connection) } {
                Ok(configuration) => {
                    let enabled = unsafe { configuration.SharingEnabled() }
                        .map(|value| value.as_bool())
                        .unwrap_or(false);

                    (
                        enabled,
                        unsafe { configuration.SharingConnectionType() }.ok(),
                    )
                }
                Err(_) => (false, None),
            };

        entries.push(ConnectionEntry {
            connection,
            guid,
            name,
            enabled,
            sharing_type,
        });
    }

    Ok(entries)
}

fn find_connection<'a>(
    connections: &'a [ConnectionEntry],
    adapter: AdapterRef<'_>,
) -> Option<&'a ConnectionEntry> {
    // Match by GUID first; the name is a fallback for virtual adapters whose
    // ICS GUID differs from the WMI `InterfaceGuid`.
    connections
        .iter()
        .find(|connection| {
            adapter.guid.is_some_and(|guid| {
                normalize_guid(guid) == normalize_guid(&connection.guid)
            })
        })
        .or_else(|| {
            connections.iter().find(|connection| {
                adapter.name.is_some_and(|name| {
                    !name.is_empty() && connection.name.eq_ignore_ascii_case(name)
                })
            })
        })
}

fn describe_connections(lang: Language, connections: &[ConnectionEntry]) -> String {
    if connections.is_empty() {
        return tr(
            lang,
            "The ICS connection list is empty.",
            "Список подключений ICS пуст.",
        )
        .to_owned();
    }

    let listed = connections
        .iter()
        .map(|connection| format!("{} [{}]", connection.name, connection.guid))
        .collect::<Vec<_>>()
        .join(", ");

    match lang {
        Language::English => format!("Available connections: {listed}."),
        Language::Russian => format!("Доступные подключения: {listed}."),
    }
}

fn configuration_error(lang: Language, name: &str, error: &windows::core::Error) -> String {
    match lang {
        Language::English => format!("Failed to get ICS settings for \"{name}\": {error}"),
        Language::Russian => format!("Не удалось получить настройки ICS для «{name}»: {error}"),
    }
}

fn sharing_error(
    lang: Language,
    action_en: &str,
    action_ru: &str,
    name: &str,
    error: &windows::core::Error,
) -> String {
    let action = tr(lang, action_en, action_ru);

    if error.code() == E_ACCESSDENIED {
        match lang {
            Language::English => format!(
                "Failed to {action} for \"{name}\": administrator rights are required. \
                 Run NetSwitch as administrator."
            ),
            Language::Russian => format!(
                "Не удалось {action} для «{name}»: требуются права администратора. \
                 Запустите NetSwitch от имени администратора."
            ),
        }
    } else {
        match lang {
            Language::English => format!("Failed to {action} for \"{name}\": {error}"),
            Language::Russian => format!("Не удалось {action} для «{name}»: {error}"),
        }
    }
}

fn bstr_to_string(value: windows::core::BSTR) -> String {
    String::from_utf16_lossy(&value)
}

/// Owns a `VARIANT` returned by `IEnumVARIANT::Next` and releases the
/// underlying COM object when it goes out of scope.
struct OwnedVariant(VARIANT);

impl Drop for OwnedVariant {
    fn drop(&mut self) {
        unsafe {
            let _ = VariantClear(&mut self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AdapterRef, IcsConnection, IcsMode, IcsState};

    fn connection(guid: &str, name: &str) -> IcsConnection {
        IcsConnection {
            guid: guid.to_owned(),
            name: name.to_owned(),
        }
    }

    fn state(public: (&str, &str), private: (&str, &str)) -> IcsState {
        IcsState {
            enabled: true,
            public_connection: Some(connection(public.0, public.1)),
            private_connection: Some(connection(private.0, private.1)),
        }
    }

    fn adapter<'a>(guid: &'a str, name: &'a str) -> AdapterRef<'a> {
        AdapterRef {
            guid: Some(guid),
            name: Some(name),
        }
    }

    #[test]
    fn detects_vpn_and_direct_modes() {
        let vpn = state(("VPN-GUID", "VPN"), ("TARGET-GUID", "TARGET"));
        assert_eq!(
            vpn.mode(
                adapter("VPN-GUID", "VPN"),
                adapter("HOME-GUID", "HOME"),
                adapter("TARGET-GUID", "TARGET"),
            ),
            IcsMode::Vpn
        );

        let direct = state(("HOME-GUID", "HOME"), ("TARGET-GUID", "TARGET"));
        assert_eq!(
            direct.mode(
                adapter("VPN-GUID", "VPN"),
                adapter("HOME-GUID", "HOME"),
                adapter("TARGET-GUID", "TARGET"),
            ),
            IcsMode::Direct
        );
    }

    #[test]
    fn falls_back_to_connection_name() {
        let vpn = state(("RAS-GUID", "VPN"), ("RAS-TARGET", "TARGET"));

        assert_eq!(
            vpn.mode(
                adapter("WMI-VPN-GUID", "VPN"),
                adapter("WMI-HOME-GUID", "HOME"),
                adapter("WMI-TARGET-GUID", "TARGET"),
            ),
            IcsMode::Vpn
        );
    }

    #[test]
    fn mismatched_state_is_unknown() {
        let state = state(("VPN-GUID", "VPN"), ("OTHER-GUID", "OTHER"));

        assert_eq!(
            state.mode(
                adapter("VPN-GUID", "VPN"),
                adapter("HOME-GUID", "HOME"),
                adapter("TARGET-GUID", "TARGET"),
            ),
            IcsMode::Unknown
        );
        assert_eq!(
            state.mode(
                adapter("OTHER-GUID", "OTHER"),
                adapter("HOME-GUID", "HOME"),
                adapter("TARGET-GUID", "TARGET"),
            ),
            IcsMode::Unknown
        );
    }

    #[test]
    fn disabled_or_missing_state_is_unknown() {
        assert_eq!(
            IcsState::default().mode(
                adapter("VPN-GUID", "VPN"),
                adapter("HOME-GUID", "HOME"),
                adapter("TARGET-GUID", "TARGET"),
            ),
            IcsMode::Unknown
        );
    }
}
