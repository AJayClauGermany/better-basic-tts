//! Where each sentence lies within the whole text.

use crate::text::Utterance;

/// What the pause around a sentence is worth, in characters. Keeps a long
/// list of one-word items from looking shorter than it is.
const PAUSE_CHARS: u64 = 6;

/// The sentences of a text on a scale from 0.0 to 1.0.
///
/// The scale is made of characters, not seconds: sentences are synthesised
/// only shortly before they are read, so the length of the audio is not known
/// up front. Speech is even enough for the difference not to matter to
/// someone looking for their place, and unlike an estimate that is corrected
/// along the way, the marker never jumps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outline {
    utterances: Vec<Utterance>,
    /// Characters up to and including each sentence.
    ends: Vec<u64>,
}

impl Outline {
    pub fn new(utterances: Vec<Utterance>) -> Self {
        let mut total = 0;
        let ends = utterances
            .iter()
            .map(|u| {
                total += u.spoken.chars().count() as u64 + PAUSE_CHARS;
                total
            })
            .collect();
        Self { utterances, ends }
    }

    pub fn utterances(&self) -> &[Utterance] {
        &self.utterances
    }

    pub fn len(&self) -> usize {
        self.utterances.len()
    }

    pub fn is_empty(&self) -> bool {
        self.utterances.is_empty()
    }

    fn total(&self) -> u64 {
        self.ends.last().copied().unwrap_or(0)
    }

    fn start(&self, index: usize) -> u64 {
        if index == 0 {
            0
        } else {
            self.ends[index - 1]
        }
    }

    /// How far along the text is, `fraction` of the way through sentence
    /// `index`.
    pub fn progress(&self, index: usize, fraction: f64) -> f32 {
        let Some(&end) = self.ends.get(index) else {
            return 0.0;
        };
        let start = self.start(index);
        let at = start as f64 + (end - start) as f64 * fraction.clamp(0.0, 1.0);
        (at / self.total() as f64) as f32
    }

    /// The sentence at `progress`, and how far into it that is.
    pub fn locate(&self, progress: f32) -> (usize, f64) {
        if self.is_empty() {
            return (0, 0.0);
        }
        let progress = if progress.is_finite() { progress } else { 0.0 };
        let at = progress.clamp(0.0, 1.0) as f64 * self.total() as f64;
        let index = self
            .ends
            .partition_point(|&end| end as f64 <= at)
            .min(self.len() - 1);
        let start = self.start(index);
        let length = (self.ends[index] - start) as f64;
        (index, ((at - start as f64) / length).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Role;

    fn outline(lengths: &[usize]) -> Outline {
        Outline::new(
            lengths
                .iter()
                .map(|&n| Utterance {
                    role: Role::paragraph(),
                    spoken: "x".repeat(n),
                    display: String::new(),
                    ends_block: false,
                })
                .collect(),
        )
    }

    #[test]
    fn long_sentences_take_more_room() {
        // With the pause: 10, 30 and 60 characters.
        let o = outline(&[4, 24, 54]);
        assert_eq!(o.progress(0, 0.0), 0.0);
        assert_eq!(o.progress(1, 0.0), 0.1);
        assert_eq!(o.progress(2, 0.0), 0.4);
        assert_eq!(o.progress(2, 0.5), 0.7);
        assert_eq!(o.progress(2, 1.0), 1.0);
    }

    #[test]
    fn locate_is_the_inverse() {
        let o = outline(&[4, 24, 54]);
        for (index, fraction) in [(0, 0.25), (1, 0.5), (2, 0.0), (2, 0.9)] {
            let (i, f) = o.locate(o.progress(index, fraction));
            assert_eq!(i, index);
            assert!((f - fraction).abs() < 1e-4, "{f} is not {fraction}");
        }
        assert_eq!(o.locate(-3.0).0, 0);
        assert_eq!(o.locate(f32::NAN).0, 0);
        assert_eq!(o.locate(1.0), (2, 1.0));
        assert_eq!(o.locate(9.0), (2, 1.0));
    }

    #[test]
    fn nothing_loaded() {
        let o = Outline::default();
        assert_eq!(o.locate(0.5), (0, 0.0));
        assert_eq!(o.progress(0, 0.5), 0.0);
    }
}
