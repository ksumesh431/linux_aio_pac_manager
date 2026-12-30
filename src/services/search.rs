//! Local, deterministic ranking for the grouped catalog.
//!
//! Search never contacts a source or stores query history. The normalized
//! representation is disposable and rebuilt from the current catalog revision.

use std::cmp::{Ordering, Reverse};

use unicode_normalization::UnicodeNormalization;

pub const NORMALIZATION_VERSION: i64 = 1;
pub const MAX_QUERY_SCALARS: usize = 128;
pub const MAX_QUERY_TOKENS: usize = 8;
pub const MAX_ALIASES: usize = 8;

const PENALTY_NAME: u32 = 0;
const PENALTY_ALIAS: u32 = 10;
const PENALTY_ID: u32 = 20;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextForm {
    pub literal: String,
    pub words: Vec<String>,
    word_lens: Vec<usize>,
}

impl TextForm {
    #[must_use]
    pub fn new(input: &str) -> Self {
        let literal = normalize(input);
        if literal.is_empty() {
            return Self::default();
        }
        let mut words = Vec::new();
        for word in literal
            .split(|character: char| is_separator(character))
            .filter(|word| !word.is_empty())
        {
            push_unique(&mut words, word);
        }
        for word in literal.split_whitespace().filter(|word| !word.is_empty()) {
            push_unique(&mut words, word);
        }
        let word_lens = words.iter().map(|word| word.chars().count()).collect();
        Self {
            literal,
            words,
            word_lens,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchableGroup {
    pub app_key: String,
    pub name: String,
    pub name_form: TextForm,
    pub alias_forms: Vec<TextForm>,
    pub id_forms: Vec<TextForm>,
}

impl SearchableGroup {
    #[must_use]
    pub fn new(app_key: String, name: String, aliases: &[String], ids: &[String]) -> Self {
        let name_form = TextForm::new(&name);
        let mut alias_forms: Vec<TextForm> = Vec::new();
        for alias in aliases {
            let form = TextForm::new(alias);
            if form.literal.is_empty() || alias_forms.iter().any(|existing| existing.literal == form.literal) {
                continue;
            }
            alias_forms.push(form);
            if alias_forms.len() == MAX_ALIASES {
                break;
            }
        }
        let mut id_forms: Vec<TextForm> = Vec::new();
        for id in ids {
            let form = TextForm::new(id);
            if form.literal.is_empty() || id_forms.iter().any(|existing| existing.literal == form.literal) {
                continue;
            }
            id_forms.push(form);
        }
        Self {
            app_key,
            name,
            name_form,
            alias_forms,
            id_forms,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryTerms {
    pub literal: String,
    pub tokens: Vec<String>,
}

impl QueryTerms {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.literal.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MatchScore {
    pub score: u32,
    pub exact_name: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Ranked<'a> {
    pub group: &'a SearchableGroup,
    pub score: u32,
    pub exact_name: bool,
}

/// Normalize display names and queries identically: Unicode NFKC, Unicode
/// lowercase, trim and collapse whitespace. Punctuation and non-Latin letters
/// stay in the literal form.
#[must_use]
pub fn normalize(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut pending_space = false;
    for character in input.nfkc().flat_map(char::to_lowercase) {
        if character.is_whitespace() {
            if !output.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            output.push(' ');
            pending_space = false;
        }
        output.push(character);
    }
    output
}

#[must_use]
pub fn parse_query(raw: &str) -> QueryTerms {
    let capped: String = raw.trim().chars().take(MAX_QUERY_SCALARS).collect();
    let mut literal = normalize(&capped);
    if literal.chars().count() > MAX_QUERY_SCALARS {
        literal = literal.chars().take(MAX_QUERY_SCALARS).collect();
        literal = literal.trim().to_owned();
    }
    let tokens = literal
        .split(|character: char| is_separator(character))
        .filter(|token| !token.is_empty())
        .take(MAX_QUERY_TOKENS)
        .map(str::to_owned)
        .collect();
    QueryTerms { literal, tokens }
}

/// Score one group against a parsed query. Every query token must match.
/// Empty queries are ordered by the caller's stable browse order.
#[must_use]
pub fn score(group: &SearchableGroup, query: &QueryTerms) -> Option<MatchScore> {
    if query.literal.is_empty() {
        return Some(MatchScore {
            score: 0,
            exact_name: false,
        });
    }
    if group.name_form.literal == query.literal {
        return Some(MatchScore {
            score: 1000,
            exact_name: true,
        });
    }
    if group.id_forms.iter().any(|form| form.literal == query.literal) {
        return Some(MatchScore {
            score: 1000,
            exact_name: false,
        });
    }
    if group.alias_forms.iter().any(|form| form.literal == query.literal) {
        return Some(MatchScore {
            score: 950,
            exact_name: false,
        });
    }
    if query.tokens.is_empty() {
        return None;
    }
    let mut total = 0_u64;
    for token in &query.tokens {
        let token_len = token.chars().count();
        total += u64::from(best_token_score(group, token, token_len)?);
    }
    Some(MatchScore {
        score: (total / query.tokens.len() as u64) as u32,
        exact_name: false,
    })
}

/// Rank a fixture set directly by the same pure rules used by the catalog.
#[must_use]
pub fn ranked<'a>(groups: &'a [SearchableGroup], query: &QueryTerms) -> Vec<Ranked<'a>> {
    let mut matches: Vec<Ranked<'a>> = groups
        .iter()
        .filter_map(|group| {
            score(group, query).map(|result| Ranked {
                group,
                score: result.score,
                exact_name: result.exact_name,
            })
        })
        .collect();
    matches.sort_by(|left, right| compare_ranked(left, right));
    matches
}

#[must_use]
pub fn compare_ranked(left: &Ranked<'_>, right: &Ranked<'_>) -> Ordering {
    right
        .score
        .cmp(&left.score)
        .then_with(|| right.exact_name.cmp(&left.exact_name))
        .then_with(|| left.group.name_form.literal.cmp(&right.group.name_form.literal))
        .then_with(|| left.group.app_key.cmp(&right.group.app_key))
}

fn best_token_score(group: &SearchableGroup, token: &str, token_len: usize) -> Option<u32> {
    let mut best: Option<u32> = None;
    if let Some(base) = best_form_match(token, token_len, &group.name_form) {
        best = Some(base.saturating_sub(PENALTY_NAME));
    }
    for form in &group.alias_forms {
        if let Some(base) = best_form_match(token, token_len, form) {
            let score = base.saturating_sub(PENALTY_ALIAS);
            if best.is_none_or(|current| score > current) {
                best = Some(score);
            }
        }
    }
    for form in &group.id_forms {
        if let Some(base) = best_form_match(token, token_len, form) {
            let score = base.saturating_sub(PENALTY_ID);
            if best.is_none_or(|current| score > current) {
                best = Some(score);
            }
        }
    }
    best
}

fn best_form_match(token: &str, token_len: usize, form: &TextForm) -> Option<u32> {
    form.words
        .iter()
        .zip(&form.word_lens)
        .filter_map(|(word, word_len)| match_word(token, token_len, word, *word_len))
        .max()
}

fn match_word(token: &str, token_len: usize, word: &str, word_len: usize) -> Option<u32> {
    if token == word {
        return Some(900);
    }
    if word.starts_with(token) {
        return Some(800);
    }
    if word.contains(token) {
        return Some(700);
    }
    if token_len < 3 || word_len + 1 < token_len || word_len > token_len + 3 {
        return None;
    }
    if within_one_edit(token, word, token_len, word_len) {
        return Some(600);
    }
    subsequence_score(token, word, token_len, word_len)
}

fn within_one_edit(left: &str, right: &str, left_len: usize, right_len: usize) -> bool {
    if left_len.abs_diff(right_len) > 1 {
        return false;
    }
    if left_len == right_len {
        let mut mismatches = left
            .chars()
            .zip(right.chars())
            .filter(|(left_char, right_char)| left_char != right_char);
        let Some((first_left, first_right)) = mismatches.next() else {
            return false;
        };
        let Some((second_left, second_right)) = mismatches.next() else {
            return true;
        };
        return mismatches.next().is_none() && first_left == second_right && second_left == first_right;
    }
    let (shorter, longer) = if left_len < right_len {
        (left, right)
    } else {
        (right, left)
    };
    let mut shorter_chars = shorter.chars();
    let mut longer_chars = longer.chars();
    let mut shorter_next = shorter_chars.next();
    let mut longer_next = longer_chars.next();
    let mut skipped = false;
    while let (Some(short_char), Some(long_char)) = (shorter_next, longer_next) {
        if short_char == long_char {
            shorter_next = shorter_chars.next();
            longer_next = longer_chars.next();
        } else if skipped {
            return false;
        } else {
            skipped = true;
            longer_next = longer_chars.next();
        }
    }
    true
}

fn subsequence_score(token: &str, word: &str, token_len: usize, word_len: usize) -> Option<u32> {
    if token_len < 3 || word_len < token_len || word_len > token_len + 3 {
        return None;
    }
    let mut remaining = token.chars();
    let first = remaining.next()?;
    let mut best_skipped: Option<usize> = None;
    for (start, _) in word.match_indices(first) {
        let mut wanted = remaining.clone();
        let mut next = wanted.next()?;
        let mut skipped = 0;
        for character in word[start + first.len_utf8()..].chars() {
            if character != next {
                skipped += 1;
                if skipped > 3 || best_skipped.is_some_and(|best| skipped >= best) {
                    break;
                }
            } else if let Some(following) = wanted.next() {
                next = following;
            } else {
                best_skipped = Some(skipped);
                break;
            }
        }
    }
    best_skipped.map(|skipped| 500 - 10 * skipped as u32)
}

const FIELD_NAME: u8 = 0;
const FIELD_ALIAS: u8 = 1;
const FIELD_ID: u8 = 2;

#[derive(Debug, Clone, Copy)]
struct CompactForm {
    literal_start: u32,
    literal_len: u32,
    word_start: u32,
    word_count: u16,
    field: u8,
}

#[derive(Debug, Clone, Copy)]
struct CompactWord {
    start: u32,
    len: u32,
    chars: u16,
}

#[derive(Debug, Clone, Copy)]
struct CompactGroup {
    app_key_start: u32,
    app_key_len: u32,
    name_start: u32,
    name_len: u32,
    summary_start: u32,
    summary_len: u32,
    form_start: u32,
    form_count: u32,
    source_start: u32,
    source_count: u32,
    flags: u8,
}

const FLAG_GROUPED: u8 = 1;
const FLAG_AUTO_ALLOWED: u8 = 2;
const FLAG_HAS_SUMMARY: u8 = 4;

/// Compact immutable arrays for the active grouped catalog.
pub struct CompactIndex {
    strings: String,
    forms: Vec<CompactForm>,
    words: Vec<CompactWord>,
    groups: Vec<CompactGroup>,
    source_offers: Vec<(u32, u32)>,
}

pub struct CompactIndexBuilder {
    strings: String,
    forms: Vec<CompactForm>,
    words: Vec<CompactWord>,
    groups: Vec<CompactGroup>,
    source_offers: Vec<(u32, u32)>,
}

impl CompactIndexBuilder {
    #[must_use]
    pub fn with_capacity(groups_hint: usize) -> Self {
        Self {
            strings: String::with_capacity(groups_hint.saturating_mul(128)),
            forms: Vec::with_capacity(groups_hint.saturating_mul(3)),
            words: Vec::with_capacity(groups_hint.saturating_mul(8)),
            groups: Vec::with_capacity(groups_hint),
            source_offers: Vec::with_capacity(groups_hint.saturating_mul(2)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_group(
        &mut self,
        app_key: &str,
        name: &str,
        summary: Option<&str>,
        aliases: &[String],
        ids: &[String],
        source_offers: &[(u32, u32)],
        grouped: bool,
        auto_allowed: bool,
    ) {
        let app_key_start = self.push_string(app_key);
        let app_key_len = app_key.len() as u32;
        let name_start = self.push_string(name);
        let name_len = name.len() as u32;
        let (summary_start, summary_len) = match summary {
            Some(summary) => (self.push_string(summary), summary.len() as u32),
            None => (0, 0),
        };
        let form_start = self.forms.len() as u32;
        self.push_form(name, FIELD_NAME);
        for alias in aliases {
            self.push_form(alias, FIELD_ALIAS);
        }
        for id in ids {
            self.push_form(id, FIELD_ID);
        }
        let form_count = self.forms.len() as u32 - form_start;
        let source_start = self.source_offers.len() as u32;
        self.source_offers.extend_from_slice(source_offers);
        let source_count = source_offers.len() as u32;
        let mut flags = 0_u8;
        if grouped {
            flags |= FLAG_GROUPED;
        }
        if auto_allowed {
            flags |= FLAG_AUTO_ALLOWED;
        }
        if summary.is_some() {
            flags |= FLAG_HAS_SUMMARY;
        }
        self.groups.push(CompactGroup {
            app_key_start,
            app_key_len,
            name_start,
            name_len,
            summary_start,
            summary_len,
            form_start,
            form_count,
            source_start,
            source_count,
            flags,
        });
    }

    #[must_use]
    pub fn finish(self) -> CompactIndex {
        CompactIndex {
            strings: self.strings,
            forms: self.forms,
            words: self.words,
            groups: self.groups,
            source_offers: self.source_offers,
        }
    }

    fn push_string(&mut self, value: &str) -> u32 {
        let start = self.strings.len() as u32;
        self.strings.push_str(value);
        start
    }

    fn push_form(&mut self, input: &str, field: u8) {
        let literal = normalize(input);
        if literal.is_empty() {
            return;
        }
        let literal_start = self.push_string(&literal);
        let literal_len = literal.len() as u32;
        let word_start = self.words.len() as u32;
        let mut word_texts: Vec<&str> = Vec::new();
        for word in literal
            .split(|character: char| is_separator(character))
            .filter(|word| !word.is_empty())
        {
            if !word_texts.contains(&word) {
                word_texts.push(word);
            }
        }
        for word in literal.split_whitespace().filter(|word| !word.is_empty()) {
            if !word_texts.contains(&word) {
                word_texts.push(word);
            }
        }
        for word in word_texts {
            // Split tokens borrow from the normalized literal already stored in the arena.
            let offset = word.as_ptr().addr() - literal.as_ptr().addr();
            let start = literal_start + offset as u32;
            let len = word.len() as u32;
            let chars = word.chars().count() as u16;
            self.words.push(CompactWord { start, len, chars });
        }
        let word_count = (self.words.len() as u32 - word_start) as u16;
        self.forms.push(CompactForm {
            literal_start,
            literal_len,
            word_start,
            word_count,
            field,
        });
    }
}

impl CompactIndex {
    #[must_use]
    pub fn len(&self) -> usize {
        self.groups.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    #[must_use]
    pub fn app_key(&self, index: usize) -> &str {
        let group = self.group(index);
        self.slice(group.app_key_start, group.app_key_len)
    }

    #[must_use]
    pub fn name(&self, index: usize) -> &str {
        let group = self.group(index);
        self.slice(group.name_start, group.name_len)
    }

    #[must_use]
    pub fn summary(&self, index: usize) -> Option<&str> {
        let group = self.group(index);
        (group.flags & FLAG_HAS_SUMMARY != 0).then(|| self.slice(group.summary_start, group.summary_len))
    }

    #[must_use]
    pub fn grouped(&self, index: usize) -> bool {
        self.group(index).flags & FLAG_GROUPED != 0
    }

    #[must_use]
    pub fn auto_allowed(&self, index: usize) -> bool {
        self.group(index).flags & FLAG_AUTO_ALLOWED != 0
    }

    #[must_use]
    pub fn source_offers(&self, index: usize) -> &[(u32, u32)] {
        let group = self.group(index);
        let start = group.source_start as usize;
        &self.source_offers[start..start + group.source_count as usize]
    }

    #[must_use]
    pub fn score(&self, index: usize, query: &QueryTerms) -> Option<MatchScore> {
        let group = self.group(index);
        if query.literal.is_empty() {
            return Some(MatchScore {
                score: 0,
                exact_name: false,
            });
        }
        let form_start = group.form_start as usize;
        let name_form = self.forms[form_start];
        if self.literal(&name_form) == query.literal {
            return Some(MatchScore {
                score: 1000,
                exact_name: true,
            });
        }
        for form in &self.forms[form_start..form_start + group.form_count as usize] {
            if form.field == FIELD_ID && self.literal(form) == query.literal {
                return Some(MatchScore {
                    score: 1000,
                    exact_name: false,
                });
            }
        }
        for form in &self.forms[form_start..form_start + group.form_count as usize] {
            if form.field == FIELD_ALIAS && self.literal(form) == query.literal {
                return Some(MatchScore {
                    score: 950,
                    exact_name: false,
                });
            }
        }
        if query.tokens.is_empty() {
            return None;
        }
        let mut total = 0_u64;
        for token in &query.tokens {
            let token_len = token.chars().count();
            total += u64::from(self.best_token_score(group, token, token_len)?);
        }
        Some(MatchScore {
            score: (total / query.tokens.len() as u64) as u32,
            exact_name: false,
        })
    }

    /// Count the matching groups and return one page of their positions: best
    /// match first, or stored order when the query is empty.
    pub fn page(
        &self,
        query: &QueryTerms,
        offset: u64,
        limit: u64,
        include: impl Fn(usize) -> bool,
    ) -> (u64, Vec<usize>) {
        let included = (0..self.len()).filter(|index| include(*index));
        if query.is_empty() {
            let mut total = 0_u64;
            let mut page = Vec::with_capacity(limit as usize);
            for index in included {
                if total >= offset && (page.len() as u64) < limit {
                    page.push(index);
                }
                total += 1;
            }
            return (total, page);
        }
        let mut matches: Vec<_> = included
            .filter_map(|index| {
                self.score(index, query)
                    .map(|result| (Reverse(result.score), Reverse(result.exact_name), index))
            })
            .collect();
        let total = matches.len() as u64;
        if offset >= total {
            return (total, Vec::new());
        }
        let start = offset as usize;
        let end = start.saturating_add(limit as usize).min(matches.len());
        if end < matches.len() {
            matches.select_nth_unstable(end);
        }
        let page = &mut matches[..end];
        if start > 0 {
            page.select_nth_unstable(start);
        }
        let page = &mut page[start..];
        page.sort_unstable();
        (total, page.iter().map(|&(_, _, index)| index).collect())
    }

    fn group(&self, index: usize) -> &CompactGroup {
        &self.groups[index]
    }

    fn slice(&self, start: u32, len: u32) -> &str {
        &self.strings[start as usize..(start + len) as usize]
    }

    fn literal(&self, form: &CompactForm) -> &str {
        self.slice(form.literal_start, form.literal_len)
    }

    fn word(&self, word: CompactWord) -> &str {
        self.slice(word.start, word.len)
    }

    fn best_token_score(&self, group: &CompactGroup, token: &str, token_len: usize) -> Option<u32> {
        let form_start = group.form_start as usize;
        let form_end = form_start + group.form_count as usize;
        let mut best: Option<u32> = None;
        let name_form = &self.forms[form_start];
        if let Some(base) = self.best_form_match(token, token_len, name_form) {
            best = Some(base.saturating_sub(PENALTY_NAME));
        }
        for form in &self.forms[form_start + 1..form_end] {
            if let Some(base) = self.best_form_match(token, token_len, form) {
                let penalty = if form.field == FIELD_ALIAS {
                    PENALTY_ALIAS
                } else {
                    PENALTY_ID
                };
                let score = base.saturating_sub(penalty);
                if best.is_none_or(|current| score > current) {
                    best = Some(score);
                }
            }
        }
        best
    }

    fn best_form_match(&self, token: &str, token_len: usize, form: &CompactForm) -> Option<u32> {
        let start = form.word_start as usize;
        let end = start + form.word_count as usize;
        self.words[start..end]
            .iter()
            .filter_map(|word| {
                let text = self.word(*word);
                match_word(token, token_len, text, word.chars as usize)
            })
            .max()
    }
}

pub fn is_separator(character: char) -> bool {
    character.is_whitespace() || matches!(character, '.' | '_' | '-' | '/')
}

fn push_unique(values: &mut Vec<String>, value: &str) {
    if !values.iter().any(|existing| existing == value) {
        values.push(value.to_owned());
    }
}
