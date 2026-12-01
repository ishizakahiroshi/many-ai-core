use many_ai_core::framing::{LineFramer, MAX_LINE_BYTES};

fn frame(input: &[u8], chunk_size: usize) -> Vec<Vec<u8>> {
    let mut framer = LineFramer::default();
    let mut frames = Vec::new();
    for chunk in input.chunks(chunk_size) {
        framer.push(chunk, |line| frames.push(line.to_vec()));
    }
    framer.finish(|line| frames.push(line.to_vec()));
    frames
}

#[test]
fn utf8_and_crlf_can_split_at_every_byte() {
    let input = "途中経過🧪\r\n\n末尾";
    let expected = ["途中経過🧪", "", "末尾"].map(|line| line.as_bytes().to_vec());
    for size in 1..=input.len() {
        assert_eq!(frame(input.as_bytes(), size), expected);
    }
}

#[test]
fn reader_boundary_crlf_and_long_unterminated_lines() {
    let mut input = vec![b'a'; 65535];
    input.extend_from_slice(b"\r\n");
    input.extend(std::iter::repeat_n(b'x', MAX_LINE_BYTES + 1));
    for size in [4095, 65536, 262144] {
        assert_eq!(
            frame(&input, size),
            [vec![b'a'; 65535], vec![b'x'; MAX_LINE_BYTES], vec![b'x']]
        );
    }
}
