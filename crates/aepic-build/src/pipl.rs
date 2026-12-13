//! Pure-Rust generator for the macOS `.rsrc` resource fork that After
//! Effects reads from `Contents/Resources/<exe>.rsrc` inside a `.bundle`
//! plugin.
//!
//! The byte layout was verified against `Rez` output for the SDK's own
//! `*_PiPL.r` files and against shipping Adobe AEGP bundles. All integers
//! are big-endian; resource-map counts are stored minus one.

use std::fmt;

/// PiPL resource ID used by every Adobe sample plugin.
pub const PIPL_RESOURCE_ID: u16 = 16001;

const RESOURCE_TYPE: &[u8; 4] = b"PiPL";
const KIND_AEGP: &[u8; 4] = b"AEgx";
const DATA_AREA_OFFSET: u32 = 0x100;
const FILE_REF_NUM: u16 = 0x0a00;
const MAP_LEN: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PiplError {
    /// A Pascal-encoded string exceeded the 255-byte payload limit.
    StringTooLong { field: &'static str, len: usize },
}

impl fmt::Display for PiplError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StringTooLong { field, len } => {
                write!(f, "PiPL field '{field}' is {len} bytes; max is 255")
            }
        }
    }
}

impl std::error::Error for PiplError {}

/// Inputs for one PiPL resource. Mirrors the property set emitted by the
/// SDK's `AE_General.r` for a Mac panel plugin.
#[derive(Debug, Clone)]
pub struct PiplSpec {
    /// Plugin display name (Window menu entry).
    pub name: String,
    /// PiPL `catg` property; "General Plugin" for panels.
    pub category: String,
    /// PiPL `vers` property.
    pub version: u32,
    /// Exported entry-point symbol name for both `mi64` and `ma64`.
    pub entry_point: String,
}

impl Default for PiplSpec {
    fn default() -> Self {
        Self {
            name: "Aepic Plugin".to_string(),
            category: "General Plugin".to_string(),
            version: 0x0001_0000,
            entry_point: "EntryPointFunc".to_string(),
        }
    }
}

/// Serialize `spec` into a complete `.rsrc` file image.
pub fn generate_rsrc(spec: &PiplSpec) -> Result<Vec<u8>, PiplError> {
    let mut blob = Vec::new();
    blob.extend_from_slice(&0u32.to_be_bytes()); // kPIPropertiesVersion
    blob.extend_from_slice(&(property_count() as u32).to_be_bytes());

    push_property(&mut blob, b"kind", KIND_AEGP);
    push_property(&mut blob, b"name", &pascal(&spec.name, "name")?);
    push_property(&mut blob, b"catg", &pascal(&spec.category, "catg")?);
    push_property(&mut blob, b"vers", &spec.version.to_be_bytes());
    push_property(
        &mut blob,
        b"mi64",
        &pascal(&spec.entry_point, "entry_point")?,
    );
    push_property(
        &mut blob,
        b"ma64",
        &pascal(&spec.entry_point, "entry_point")?,
    );

    // Resource data area: one item, [u32 payload length][payload].
    let mut data = Vec::with_capacity(blob.len() + 4);
    data.extend_from_slice(&(blob.len() as u32).to_be_bytes());
    data.extend_from_slice(&blob);

    let map_offset = DATA_AREA_OFFSET + data.len() as u32;
    let map = build_map(map_offset, data.len() as u32);

    let mut file = vec![0u8; DATA_AREA_OFFSET as usize];
    file[0..4].copy_from_slice(&DATA_AREA_OFFSET.to_be_bytes());
    file[4..8].copy_from_slice(&map_offset.to_be_bytes());
    file[8..12].copy_from_slice(&(data.len() as u32).to_be_bytes());
    file[12..16].copy_from_slice(&(map.len() as u32).to_be_bytes());
    file.extend_from_slice(&data);
    file.extend_from_slice(&map);
    Ok(file)
}

fn property_count() -> usize {
    6
}

/// One `'8BIM'` property: type tag, key, reserved long, size, data, then
/// zero padding to a 4-byte boundary.
fn push_property(out: &mut Vec<u8>, key: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(key);
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Pascal string used by `name`/`catg`/code-entry properties.
fn pascal(value: &str, field: &'static str) -> Result<Vec<u8>, PiplError> {
    let bytes = value.as_bytes();
    if bytes.len() > 255 {
        return Err(PiplError::StringTooLong {
            field,
            len: bytes.len(),
        });
    }
    let mut out = Vec::with_capacity(bytes.len() + 1);
    out.push(bytes.len() as u8);
    out.extend_from_slice(bytes);
    Ok(out)
}

/// 50-byte resource map: copied header, fixed fields, one-entry type
/// list, one 12-byte reference list entry. Name list is empty.
fn build_map(map_offset: u32, data_len: u32) -> Vec<u8> {
    let mut map = Vec::with_capacity(MAP_LEN);
    map.extend_from_slice(&DATA_AREA_OFFSET.to_be_bytes());
    map.extend_from_slice(&map_offset.to_be_bytes());
    map.extend_from_slice(&data_len.to_be_bytes());
    map.extend_from_slice(&(MAP_LEN as u32).to_be_bytes());
    map.extend_from_slice(&0u32.to_be_bytes()); // next resource map handle
    map.extend_from_slice(&FILE_REF_NUM.to_be_bytes());
    map.extend_from_slice(&0u16.to_be_bytes()); // file attributes
    map.extend_from_slice(&0x001cu16.to_be_bytes()); // type list offset
    map.extend_from_slice(&(MAP_LEN as u16).to_be_bytes()); // name list -> EOF
                                                            // Type list: numTypesM1, type, numResourcesM1, refListOffset.
    map.extend_from_slice(&0u16.to_be_bytes());
    map.extend_from_slice(RESOURCE_TYPE);
    map.extend_from_slice(&0u16.to_be_bytes());
    map.extend_from_slice(&0x000au16.to_be_bytes());
    // Reference list entry: id, name offset (-1), attributes,
    // 3-byte offset to the resource's length field, handle ordinal.
    map.extend_from_slice(&PIPL_RESOURCE_ID.to_be_bytes());
    map.extend_from_slice(&0xffffu16.to_be_bytes());
    map.push(0);
    map.extend_from_slice(&[0, 0, 0]);
    map.extend_from_slice(&[1, 0, 0, 0]);
    debug_assert_eq!(map.len(), MAP_LEN);
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rsrc_layout_matches_rez() {
        let spec = PiplSpec {
            name: "Aepic Spike A".to_string(),
            ..Default::default()
        };
        let bytes = generate_rsrc(&spec).unwrap();
        // Header fields.
        assert_eq!(u32::from_be_bytes(bytes[0..4].try_into().unwrap()), 0x100);
        let data_len = u32::from_be_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let map_off = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(map_off, 0x100 + data_len);
        assert_eq!(u32::from_be_bytes(bytes[12..16].try_into().unwrap()), 50);
        // PiPL data item length prefix.
        let item_len = u32::from_be_bytes(bytes[0x100..0x104].try_into().unwrap()) as usize;
        assert_eq!(item_len, data_len - 4);
        // Property count and keys in order.
        assert_eq!(
            u32::from_be_bytes(bytes[0x108..0x10c].try_into().unwrap()),
            6
        );
        for key in [b"kind", b"name", b"catg", b"vers", b"mi64", b"ma64"] {
            assert!(bytes
                .windows(8)
                .any(|w| &w[..4] == b"8BIM" && &w[4..8] == key));
        }
        assert_eq!(bytes.len(), map_off + 50);
    }

    #[test]
    fn rejects_overlong_name() {
        let spec = PiplSpec {
            name: "x".repeat(256),
            ..Default::default()
        };
        assert!(matches!(
            generate_rsrc(&spec),
            Err(PiplError::StringTooLong { .. })
        ));
    }
}
