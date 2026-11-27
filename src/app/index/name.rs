use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    marker::PhantomData,
    ptr::NonNull,
};

const PLAIN: u8 = 0;
const RAW: u8 = 1;
const CASE_BITS: u8 = 2;

// Entries keep their directory (and therefore this arena) alive. Appends never
// move a block or modify a published name, including when another thread reads.
#[derive(Debug, Default)]
pub(super) struct Arena {
    blocks: Vec<Vec<u8>>,
    scratch: Vec<u8>,
}
impl Arena {
    pub fn storage_bytes(&self) -> usize {
        self.blocks.capacity() * std::mem::size_of::<Vec<u8>>()
            + self.blocks.iter().map(Vec::capacity).sum::<usize>()
            + self.scratch.capacity()
    }
    pub fn insert(&mut self, name: &OsStr) -> NonNull<u8> {
        let native = name.as_encoded_bytes();
        let lower = name.to_string_lossy().to_lowercase();
        let mode = if name.to_str() == Some(lower.as_str()) {
            PLAIN
        } else if name.to_str().is_some()
            && native.len() == lower.len()
            && native
                .iter()
                .zip(lower.bytes())
                .all(|(&a, b)| a == b || a.is_ascii_uppercase() && a.to_ascii_lowercase() == b)
        {
            CASE_BITS
        } else {
            RAW
        };
        let length = u32::try_from(native.len()).expect("Native name exceeds 4 GiB");
        let bytes = &mut self.scratch;
        bytes.clear();
        bytes.push((mode << 6) | if native.len() < 63 { length as u8 } else { 63 });
        if native.len() >= 63 {
            bytes.extend_from_slice(&length.to_le_bytes());
        }
        if mode == RAW {
            let lower_length = u32::try_from(lower.len()).expect("Lowercase name exceeds 4 GiB");
            bytes.extend_from_slice(&lower_length.to_le_bytes());
        }
        bytes.extend_from_slice(if mode == CASE_BITS {
            lower.as_bytes()
        } else {
            native
        });
        if mode == RAW {
            bytes.extend_from_slice(lower.as_bytes());
        } else if mode == CASE_BITS {
            let mask = bytes.len();
            bytes.resize(mask + native.len().div_ceil(8), 0);
            for (i, (&a, b)) in native.iter().zip(lower.bytes()).enumerate() {
                if a != b {
                    bytes[mask + i / 8] |= 1 << (i % 8);
                }
            }
        }
        if self
            .blocks
            .last()
            .is_none_or(|b| b.capacity() - b.len() < bytes.len())
        {
            let capacity = self
                .blocks
                .last()
                .map_or(1024, |b| b.capacity().saturating_mul(2))
                .min(64 * 1024)
                .max(bytes.len());
            self.blocks.push(Vec::with_capacity(capacity));
        }
        let block = self.blocks.last_mut().unwrap();
        let offset = block.len();
        block.extend_from_slice(bytes);
        // SAFETY: the initialized encoding includes at least its header byte.
        // Sufficient spare capacity was checked before appending, so existing
        // pointers cannot be invalidated by Vec reallocation.
        unsafe { NonNull::new_unchecked(block.as_mut_ptr().add(offset)) }
    }
}

// A borrowed view: its lifetime is tied to the Entry retaining the arena owner.
pub(super) struct Name<'a> {
    bytes: &'a [u8],
    native: std::ops::Range<usize>,
    _owner: PhantomData<&'a Arena>,
}
impl<'a> Name<'a> {
    // SAFETY: ptr must point to a complete, immutable Arena::insert encoding,
    // and that arena must outlive 'a. Only Entry constructs these views.
    pub unsafe fn from_ptr(ptr: NonNull<u8>) -> Self {
        let p = ptr.as_ptr();
        // SAFETY: the caller guarantees a complete private encoding. Lengths
        // were checked when written; this representation is never deserialized.
        let (bytes, native) = unsafe {
            let first = p.read();
            let (mut header, length) = if first & 63 == 63 {
                (
                    5,
                    u32::from_le(p.add(1).cast::<u32>().read_unaligned()) as usize,
                )
            } else {
                (1, (first & 63) as usize)
            };
            let extra = match first >> 6 {
                RAW => {
                    let len = u32::from_le(p.add(header).cast::<u32>().read_unaligned()) as usize;
                    header += 4;
                    len
                }
                CASE_BITS => length.div_ceil(8),
                _ => 0,
            };
            (
                std::slice::from_raw_parts(p, header + length + extra),
                header..header + length,
            )
        };
        Self {
            bytes,
            native,
            _owner: PhantomData,
        }
    }
    fn mode(&self) -> u8 {
        self.bytes[0] >> 6
    }
    pub fn native(&self) -> Cow<'a, OsStr> {
        if self.mode() == CASE_BITS {
            let mask = &self.bytes[self.native.end..];
            let mut native = self.bytes[self.native.clone()].to_vec();
            for (i, byte) in native.iter_mut().enumerate() {
                if mask[i / 8] & (1 << (i % 8)) != 0 {
                    *byte = byte.to_ascii_uppercase();
                }
            }
            // SAFETY: this mode accepts valid UTF8 with ASCII-only case changes.
            Cow::Owned(OsString::from(unsafe {
                String::from_utf8_unchecked(native)
            }))
        } else {
            // SAFETY: these complete native bytes came from OsStr on this same
            // platform; Arena never mutates their contents or boundaries.
            Cow::Borrowed(unsafe {
                OsStr::from_encoded_bytes_unchecked(&self.bytes[self.native.clone()])
            })
        }
    }
    pub fn display(&self) -> Cow<'a, str> {
        match self.native() {
            Cow::Borrowed(name) => crate::os::paths::display(std::path::Path::new(name)),
            Cow::Owned(name) => {
                Cow::Owned(crate::os::paths::display(std::path::Path::new(&name)).into_owned())
            }
        }
    }
    pub fn lower(&self) -> &'a str {
        let bytes = if self.mode() == RAW {
            &self.bytes[self.native.end..]
        } else {
            &self.bytes[self.native.clone()]
        };
        // SAFETY: RAW/CASE_BITS store String::to_lowercase output. PLAIN checked
        // the native value was already identical to this valid UTF8 string.
        unsafe { std::str::from_utf8_unchecked(bytes) }
    }
}
