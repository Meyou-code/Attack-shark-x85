//! Le X85 est-il relié en Bluetooth ? Dans ce mode, il ne se configure pas, on l'affiche seulement.

use hidapi::{BusType, DeviceInfo, HidApi};

const SONIX: u16 = 0x0C45;

pub fn keyboards(api: &HidApi) -> impl Iterator<Item = &DeviceInfo> {
    api.device_list().filter(|d| matches!(d.bus_type(), BusType::Bluetooth) && (d.usage_page(), d.usage()) == (1, 6))
}

pub fn is_x85(vendor: u16, name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    vendor == SONIX || name.contains("X85") || name.contains("ATTACK SHARK")
}

/// Windows garde la fiche des appareils jumelés : il faut aussi que celui-ci soit connecté.
pub fn connected(api: &HidApi) -> bool {
    keyboards(api)
        .filter(|d| is_x85(d.vendor_id(), d.product_string().unwrap_or("")))
        .any(|d| is_connected(&d.path().to_string_lossy()))
}

/// `\\?\HID#appareil#instance#{classe}` devient `HID\appareil\instance`.
#[cfg_attr(not(windows), allow(dead_code))]
fn instance_id(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.strip_prefix(r"\\?\")?.split('#').collect();
    (parts.len() >= 4).then(|| parts[..3].join("\\"))
}

/// Remonte du clavier à l'appareil Bluetooth, qui porte l'état de connexion.
#[cfg(windows)]
pub fn is_connected(path: &str) -> bool {
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_Get_Parent, CM_Locate_DevNodeW, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
    };
    use windows_sys::Win32::Foundation::DEVPROPKEY;

    /// « Est connecté », lisible aussi avec `Get-PnpDeviceProperty`.
    const IS_CONNECTED: DEVPROPKEY =
        DEVPROPKEY { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };

    let Some(id) = instance_id(path) else { return false };
    let id: Vec<u16> = id.encode_utf16().chain([0]).collect();
    let mut node = 0;
    // SAFETY : tampons locaux, tailles exactes, identifiant terminé par zéro.
    unsafe {
        if CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
            return false;
        }
        for _ in 0..5 {
            let (mut kind, mut value, mut size) = (0, 0u8, 1);
            if CM_Get_DevNode_PropertyW(node, &IS_CONNECTED, &mut kind, &mut value, &mut size, 0) == CR_SUCCESS {
                return value != 0;
            }
            let mut parent = 0;
            if CM_Get_Parent(&mut parent, node, 0) != CR_SUCCESS {
                return false;
            }
            node = parent;
        }
    }
    false
}

/// Sous Linux, un clavier Bluetooth listé est un clavier connecté.
#[cfg(not(windows))]
pub fn is_connected(_: &str) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_path_to_instance() {
        let path = r"\\?\HID#{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020c45_PID&8006&Col01#a&1b2&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}\KBD";
        assert_eq!(
            instance_id(path).unwrap(),
            r"HID\{00001812-0000-1000-8000-00805f9b34fb}_Dev_VID&020c45_PID&8006&Col01\a&1b2&0&0000"
        );
        assert_eq!(instance_id("/dev/hidraw0"), None);
    }

    #[test]
    fn only_the_x85_counts() {
        assert!(is_x85(0x0C45, "") && is_x85(0x05AC, "Attack Shark X85-1") && !is_x85(0x046D, "MX Keys"));
    }
}
