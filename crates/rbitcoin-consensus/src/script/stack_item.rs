//! One element of the script stack.

use std::ops::Deref;
use std::rc::Rc;

use rbitcoin_primitives::{scriptnum_encode_array, SCRIPTNUM_ENCODE_MAX};

/// Holds every opcode result but a 32-byte digest.
const INLINE_MAX: usize = 22;
const _: () = assert!(SCRIPTNUM_ENCODE_MAX <= INLINE_MAX);
/// `OP_ROLL` shifts up to 999 of these, so an item stays as small as a `Vec`.
const _: () = assert!(size_of::<StackItem<'_>>() == size_of::<Vec<u8>>());

/// An immutable script stack element.
///
/// No opcode edits an element or builds one longer than 32 bytes. A longer
/// element is therefore always a witness item or a script push, and borrows
/// the transaction for `'a`. A clone copies at most 24 bytes, never a
/// long item's bytes.
#[derive(Clone, Debug)]
pub struct StackItem<'a>(Repr<'a>);

#[derive(Clone, Debug)]
enum Repr<'a> {
    Borrowed(&'a [u8]),
    Inline { len: u8, bytes: [u8; INLINE_MAX] },
    Digest32(Rc<[u8; 32]>),
}

impl<'a> StackItem<'a> {
    pub(crate) const EMPTY: Self = Self(Repr::Borrowed(&[]));
    pub(crate) const ONE: Self = Self(Repr::Borrowed(&[1]));

    /// A witness item or a script push.
    #[inline]
    #[doc(hidden)]
    pub fn borrowed(bytes: &'a [u8]) -> Self {
        Self(Repr::Borrowed(bytes))
    }

    #[inline]
    pub(crate) fn boolean(value: bool) -> Self {
        if value {
            Self::ONE
        } else {
            Self::EMPTY
        }
    }

    #[inline]
    pub(crate) fn number(value: i64) -> Self {
        let (encoded, len) = scriptnum_encode_array(value);
        Self::inline(encoded, len)
    }

    pub(crate) fn digest20(digest: [u8; 20]) -> Self {
        Self::inline(digest, 20)
    }

    pub(crate) fn digest32(digest: [u8; 32]) -> Self {
        Self(Repr::Digest32(Rc::new(digest)))
    }

    /// The first `len` bytes of `src`. The copy is `N` bytes, a constant.
    #[inline]
    fn inline<const N: usize>(src: [u8; N], len: usize) -> Self {
        let mut bytes = [0; INLINE_MAX];
        bytes[..N].copy_from_slice(&src);
        Self(Repr::Inline {
            len: len as u8,
            bytes,
        })
    }
}

impl Deref for StackItem<'_> {
    type Target = [u8];

    #[inline]
    fn deref(&self) -> &[u8] {
        match &self.0 {
            Repr::Borrowed(bytes) => bytes,
            Repr::Inline { len, bytes } => &bytes[..usize::from(*len)],
            Repr::Digest32(digest) => digest.as_slice(),
        }
    }
}
