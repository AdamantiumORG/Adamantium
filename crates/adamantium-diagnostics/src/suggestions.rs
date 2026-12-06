use adamantium_ast::Span;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Applicability {
    MachineApplicable,
    MaybeIncorrect,
    HasPlaceholders,
    Unspecified,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Edit {
    pub span: Span,
    pub replacement: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suggestion {
    pub message: String,
    pub applicability: Applicability,
    pub edits: Vec<Edit>,
}

impl Suggestion {
    pub fn apply(&self, source: &str) -> Result<String, &'static str> {
        apply_edits(source, self.edits.iter())
    }

    /// Materialize only the affected lines for terminal previews.
    pub(crate) fn preview<'a>(&self, source: &'a str) -> Result<(&'a str, String), &'static str> {
        let edits = validated_edits(source, self.edits.iter())?;
        let Some(first) = edits.first() else {
            return Ok(("", String::new()));
        };
        let last = edits.last().unwrap();
        let start = source[..first.span.start as usize]
            .rfind('\n')
            .map_or(0, |offset| offset + 1);
        let end = last.span.end as usize;
        let end = source[end..]
            .find('\n')
            .map_or(source.len(), |offset| end + offset + 1);
        let original = &source[start..end];
        let mut fixed = String::new();
        let mut cursor = start;
        for edit in edits {
            fixed.push_str(&source[cursor..edit.span.start as usize]);
            fixed.push_str(&edit.replacement);
            cursor = edit.span.end as usize;
        }
        fixed.push_str(&source[cursor..end]);
        Ok((original, fixed))
    }
}

pub fn apply_machine_applicable(
    source: &str,
    suggestions: &[Suggestion],
) -> Result<String, &'static str> {
    apply_edits(
        source,
        suggestions
            .iter()
            .filter(|suggestion| suggestion.applicability == Applicability::MachineApplicable)
            .flat_map(|suggestion| &suggestion.edits),
    )
}

fn validated_edits<'a>(
    source: &str,
    edits: impl Iterator<Item = &'a Edit>,
) -> Result<Vec<&'a Edit>, &'static str> {
    let mut edits = edits.collect::<Vec<_>>();
    edits.sort_by_key(|edit| (edit.span.start, edit.span.end));
    let mut previous: Option<Span> = None;
    for edit in &edits {
        let span = edit.span;
        if source.get(span.start as usize..span.end as usize).is_none() {
            return Err("edit span is outside the source or splits a UTF-8 character");
        }
        if previous.is_some_and(|last| span.start < last.end || span.start == last.start) {
            return Err("suggested edits overlap or conflict");
        }
        previous = Some(span);
    }
    Ok(edits)
}

fn apply_edits<'a>(
    source: &str,
    edits: impl Iterator<Item = &'a Edit>,
) -> Result<String, &'static str> {
    let edits = validated_edits(source, edits)?;
    let mut fixed = String::with_capacity(source.len());
    let mut cursor = 0;
    for edit in edits {
        fixed.push_str(&source[cursor..edit.span.start as usize]);
        fixed.push_str(&edit.replacement);
        cursor = edit.span.end as usize;
    }
    fixed.push_str(&source[cursor..]);
    Ok(fixed)
}
