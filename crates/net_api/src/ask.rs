// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What anyone may ask a server without joining it. Nothing of this is encrypted, and
//! whoever answers can say anything, so it is only for choosing a server. Its key is
//! checked when someone joins it.

/// Questions are padded to this, so that no answer is larger than its question. Otherwise
/// servers could be made to flood someone whose address was forged.
pub const QUESTION_SIZE: usize = 256;
/// What a server says of itself.
pub const MAX_ABOUT: usize = QUESTION_SIZE - START;
/// The mark and the number.
const START: usize = 2 + 8;
/// No packet of `net_noise` starts like these.
const QUESTION: [u8; 2] = *b"I?";
const ANSWER: [u8; 2] = *b"I!";

/// The number comes back in the answer. It should be random, so that only those who got the
/// question can answer it.
pub fn question(number: u64) -> Vec<u8> {
    let mut packet = [&QUESTION[..], &number.to_le_bytes()].concat();
    packet.resize(QUESTION_SIZE, 0);
    packet
}

/// The number of a question. `None` if this is none.
pub fn read_question(packet: &[u8]) -> Option<u64> {
    if packet.len() != QUESTION_SIZE {
        return None;
    }
    let (number, _) = packet.strip_prefix(&QUESTION)?.split_first_chunk()?;
    Some(u64::from_le_bytes(*number))
}

/// `about` is at most [`MAX_ABOUT`] bytes.
pub fn answer(number: u64, about: &[u8]) -> Vec<u8> {
    [&ANSWER[..], &number.to_le_bytes(), about].concat()
}

/// The number of the question, and what the server says of itself.
pub fn read_answer(packet: &[u8]) -> Option<(u64, &[u8])> {
    let (number, about) = packet.strip_prefix(&ANSWER)?.split_first_chunk()?;
    (about.len() <= MAX_ABOUT).then_some((u64::from_le_bytes(*number), about))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_answer_is_larger_than_its_question() {
        let question = question(7);
        assert_eq!(read_question(&question), Some(7));
        let answer = answer(7, &[1; MAX_ABOUT]);
        assert!(answer.len() <= question.len());
        assert_eq!(read_answer(&answer), Some((7, &[1; MAX_ABOUT][..])));
        assert_eq!(read_question(&answer), None);
        assert_eq!(read_question(&question[1..]), None);
    }
}
