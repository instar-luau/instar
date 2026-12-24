#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Match {
    Whole,
    Start,
    Words,
    Letters,
}

pub(crate) fn matching(name: &str, typed: &str) -> Option<Match> {
    if name.eq_ignore_ascii_case(typed) {
        return Some(Match::Whole);
    }

    let name = name.as_bytes();
    let typed = typed.as_bytes();

    if name
        .get(..typed.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(typed))
    {
        return Some(Match::Start);
    }

    if follows(name, typed, 0) {
        return Some(Match::Words);
    }

    let mut letters = name.iter();

    typed
        .iter()
        .all(|wanted| letters.any(|letter| letter.eq_ignore_ascii_case(wanted)))
        .then_some(Match::Letters)
}

fn follows(name: &[u8], typed: &[u8], from: usize) -> bool {
    if typed.is_empty() {
        return true;
    }

    (from..name.len())
        .filter(|start| is_boundary(name, *start))
        .any(|start| {
            let length = name[start..]
                .iter()
                .zip(typed)
                .take_while(|(letter, wanted)| letter.eq_ignore_ascii_case(wanted))
                .count();

            (1..=length)
                .rev()
                .any(|length| follows(name, &typed[length..], start + length))
        })
}

fn is_boundary(name: &[u8], index: usize) -> bool {
    let Some(previous) = index.checked_sub(1).map(|index| name[index]) else {
        return true;
    };

    let is_acronym_end =
        previous.is_ascii_uppercase() && name.get(index + 1).is_some_and(u8::is_ascii_lowercase);

    !previous.is_ascii_alphanumeric()
        || name[index].is_ascii_uppercase() && (!previous.is_ascii_uppercase() || is_acronym_end)
}
