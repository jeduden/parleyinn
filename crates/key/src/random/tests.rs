use super::*;

/// A source that fills only the first bytes asked of it, with the ones
/// it holds, and reports success.
struct Fills(&'static [u8]);

impl Entropy for Fills {
    fn fill<'b>(&mut self, buf: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
        Ok(buf[..self.0.len()].write_copy_of_slice(self.0))
    }
}

#[test]
fn os_entropy_fills_all_of_the_buffer_afresh() {
    let (mut a, mut b) = ([MaybeUninit::uninit(); 32], [MaybeUninit::uninit(); 32]);

    let a = OsEntropy.fill(&mut a).unwrap();
    let b = OsEntropy.fill(&mut b).unwrap();

    assert_eq!((a.len(), b.len()), (32, 32));
    assert_ne!(a, [0; 32]);
    assert_ne!(a, b);
}

#[test]
fn counted_entropy_fills_each_buffer_with_its_next_byte() {
    let mut e = Counted::default();

    assert_eq!(draw::<2>(&mut e).unwrap(), [1, 1]);
    assert_eq!(draw::<2>(&mut e).unwrap(), [2, 2]);
}

#[test]
fn a_draw_is_exactly_the_bytes_the_source_filled() {
    assert_eq!(draw::<3>(&mut Fills(&[7, 0, 9])).unwrap(), [7, 0, 9]);
}

/// A source that reports success without filling the buffer would
/// otherwise mint a key anyone knows.
#[test]
fn a_source_that_fills_fewer_bytes_than_asked_makes_a_draw_fail() {
    let failed = |filled| draw::<32>(&mut Fills(filled)).unwrap_err().to_string();

    assert_eq!(
        failed(&[]),
        "draw random bytes: the source filled 0 of the 32 bytes asked"
    );
    assert_eq!(
        failed(&[1; 31]),
        "draw random bytes: the source filled 31 of the 32 bytes asked"
    );
}

#[test]
fn a_source_that_fails_makes_a_draw_fail_with_its_error() {
    struct Dry;
    impl Entropy for Dry {
        fn fill<'b>(&mut self, _: &'b mut [MaybeUninit<u8>]) -> Result<&'b mut [u8], KeyError> {
            Err(KeyError::Entropy("dry".into()))
        }
    }

    let err = draw::<32>(&mut Dry).unwrap_err();

    assert!(matches!(err, KeyError::Entropy(e) if e == "dry"));
}
