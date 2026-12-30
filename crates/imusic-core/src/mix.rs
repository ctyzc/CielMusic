//! Mix: tempo, key and beats of songs and how one song goes over into the
//! next in time with both.

use imusic_audio::{Blend, Curve, EqBlend, FilterBlend, VolumeBlend};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tempo {
    pub bpm: f32,
    /// Place on the Camelot wheel, like "8A". Empty when it is not known.
    pub key: String,
    /// Color of that key as 0xRRGGBB.
    pub color: Option<u32>,
}

/// Where the beats of a song are, and what it sounds like between them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grid {
    /// Time of every beat in ms, and whether a bar begins with it.
    pub beats: Vec<(u32, bool)>,
    /// Display amplitudes of lows, mids and highs, evenly spread over the song.
    pub wave: Vec<[u8; 3]>,
}

/// Ready-made transitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    Fade,
    Rise,
    Blend,
    Wave,
    Melt,
    Slam,
    Dissolve,
    Surge,
    Afterglow,
    NoTransition,
}
impl Preset {
    pub const ALL: [Self; 10] = [
        Self::Fade, Self::Rise, Self::Blend, Self::Wave, Self::Melt,
        Self::Slam, Self::Dissolve, Self::Surge, Self::Afterglow, Self::NoTransition,
    ];
    /// The name of this transition.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fade => "Fade",
            Self::Rise => "Rise",
            Self::Blend => "Blend",
            Self::Wave => "Wave",
            Self::Melt => "Melt",
            Self::Slam => "Slam",
            Self::Dissolve => "Dissolve",
            Self::Surge => "Surge",
            Self::Afterglow => "Afterglow",
            Self::NoTransition => "No transition",
        }
    }
    /// The settings this preset starts from.
    pub fn transition(self) -> Transition {
        let mut t = Transition { preset: Some(self), ..Default::default() };
        match self {
            Self::Fade => { t.eq = EqBlend::None; }
            Self::Rise => { t.volume = VolumeBlend::Overlap; }
            Self::Blend => { t.volume = VolumeBlend::Overlap; t.eq = EqBlend::EqSwap; }
            Self::Wave => { t.volume = VolumeBlend::Overlap; t.filter = FilterBlend::LowPassIn; }
            Self::Melt => { t.volume = VolumeBlend::Overlap; t.filter = FilterBlend::HighPassIn; }
            Self::Slam => { t.volume = VolumeBlend::Cut; t.eq = EqBlend::None; }
            Self::Dissolve => { t.volume = VolumeBlend::FadeInFadeOut; t.eq = EqBlend::None; }
            Self::Surge => { t.volume = VolumeBlend::Overlap; t.filter = FilterBlend::HighPass; }
            Self::Afterglow => { t.eq = EqBlend::EqSwap; }
            Self::NoTransition => { t.volume = VolumeBlend::Cut; t.eq = EqBlend::None; }
        }
        t
    }
}
/// Effects for the outgoing song.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FxStyle {
    #[default]
    None,
    ReverbOutCentre,
    ReverbCutEnd,
    ReverbOutEnd,
    EchoHalfCutEnd,
    EchoHalfOutEnd,
    Echo3QCutEnd,
    Echo3QOutEnd,
    Echo1CutEnd,
    Echo1OutEnd,
    DelayHalfCutEnd,
    Delay3QCutEnd,
}
impl FxStyle {
    pub const ALL: [Self; 12] = [
        Self::None, Self::ReverbOutCentre, Self::ReverbCutEnd, Self::ReverbOutEnd,
        Self::EchoHalfCutEnd, Self::EchoHalfOutEnd, Self::Echo3QCutEnd, Self::Echo3QOutEnd,
        Self::Echo1CutEnd, Self::Echo1OutEnd, Self::DelayHalfCutEnd, Self::Delay3QCutEnd,
    ];
    /// The options shown in the Spotify control menu, in order.
    pub const MENU: [Self; 12] = [
        Self::ReverbOutCentre, Self::ReverbCutEnd, Self::ReverbOutEnd, Self::DelayHalfCutEnd,
        Self::Delay3QCutEnd, Self::EchoHalfCutEnd, Self::EchoHalfOutEnd, Self::Echo3QCutEnd,
        Self::Echo3QOutEnd, Self::Echo1CutEnd, Self::Echo1OutEnd, Self::None,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ReverbOutCentre => "Reverb out center",
            Self::ReverbCutEnd => "Reverb cut end",
            Self::ReverbOutEnd => "Reverb out end",
            Self::EchoHalfCutEnd => "Echo ½ cut end",
            Self::EchoHalfOutEnd => "Echo ½ out end",
            Self::Echo3QCutEnd => "Echo ¾ cut end",
            Self::Echo3QOutEnd => "Echo ¾ out end",
            Self::Echo1CutEnd => "Echo 1 cut end",
            Self::Echo1OutEnd => "Echo 1 out end",
            Self::DelayHalfCutEnd => "Delay ½ cut end",
            Self::Delay3QCutEnd => "Delay ¾ cut end",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopStyle {
    #[default]
    None,
    OneBeat,
    TwoBeat,
    FourBeat,
    EightBeat,
    SixteenBeat,
    HalvingEnd,
}
impl LoopStyle {
    pub fn beats(self) -> u8 {
        match self {
            Self::None => 0,
            Self::OneBeat => 1,
            Self::TwoBeat => 2,
            Self::FourBeat | Self::HalvingEnd => 4,
            Self::EightBeat => 8,
            Self::SixteenBeat => 16,
        }
    }

    pub const ALL: [Self; 7] = [
        Self::None, Self::OneBeat, Self::TwoBeat, Self::FourBeat,
        Self::EightBeat, Self::SixteenBeat, Self::HalvingEnd,
    ];
    /// The options shown in the Spotify control menu, in order.
    pub const MENU: [Self; 7] = [
        Self::OneBeat, Self::TwoBeat, Self::FourBeat, Self::EightBeat,
        Self::SixteenBeat, Self::HalvingEnd, Self::None,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::OneBeat => "1 beat loop",
            Self::TwoBeat => "2 beat loop",
            Self::FourBeat => "4 beat loop",
            Self::EightBeat => "8 beat loop",
            Self::SixteenBeat => "16 beat loop",
            Self::HalvingEnd => "Loop halving",
        }
    }
}
/// Whether the incoming song is speed-matched to the outgoing one's beat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Beatmatch {
    /// Match when both songs have a usable beat grid.
    #[default]
    Auto,
    On,
    Off,
}
/// What the listener chose for a pair of songs. Without a choice [`plan`] decides.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    pub bars: u8,
    pub volume: VolumeBlend,
    pub eq: EqBlend,
    pub filter: FilterBlend,
    /// Beats that the way out of the first song and the way into the second are moved by.
    pub shift: [i16; 2],
    /// Explicit source positions for free dragging and millisecond nudges. Older
    /// saved transitions use the beat-relative shifts above.
    pub start_ms: [Option<u64>; 2],
    /// Hand-shaped curves for the outgoing and incoming lane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_out_curve: Option<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume_in_curve: Option<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_out_curve: Option<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_in_curve: Option<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_out_curve: Option<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_in_curve: Option<Curve>,
    /// The named preset this came from, or `None` for a hand-tuned transition.
    #[serde(default)]
    pub preset: Option<Preset>,
    /// Extra effect, available after opting into the new effects.
    #[serde(default)]
    pub effect: FxStyle,
    /// Loop pointed at the end of the overlap, available after opting in.
    #[serde(default)]
    pub looping: LoopStyle,
    /// Whether the incoming song is sped up to match the outgoing one's beat.
    #[serde(default)]
    pub beatmatch: Beatmatch,
}
impl Default for Transition {
    fn default() -> Self {
        Self {
            bars: 8,
            volume: VolumeBlend::Smooth,
            eq: EqBlend::BassSwap,
            filter: FilterBlend::None,
            shift: [0; 2],
            start_ms: [None; 2],
            volume_out_curve: None,
            volume_in_curve: None,
            eq_out_curve: None,
            eq_in_curve: None,
            filter_out_curve: None,
            filter_in_curve: None,
            preset: None,
            effect: FxStyle::None,
            looping: LoopStyle::None,
            beatmatch: Beatmatch::Auto,
        }
    }
}
/// Ready-made transitions, in the order Spotify lists them.
pub const PRESETS: [Preset; 10] = Preset::ALL;

/// What [`plan`] knows about a song. Tempo is 0 and there is no grid when Spotify has none.
#[derive(Clone, Copy)]
pub struct Song<'a> {
    pub duration_ms: u64,
    pub bpm: f32,
    pub grid: Option<&'a Grid>,
}
impl Song<'_> {
    fn beat_ms(&self) -> f32 {
        if self.bpm > 0. { 60_000. / self.bpm } else { 500. }
    }
    fn beats(&self) -> &[(u32, bool)] {
        self.grid.map_or(&[], |g| &g.beats)
    }
    fn bars_ms(&self, count: u8) -> u64 {
        let mut bars = self.beats().iter().enumerate().filter(|(_, b)| b.1).map(|(i, _)| i);
        let per_bar = bars.next().zip(bars.next()).map_or(4, |(from, to)| to - from);
        (f32::from(count) * per_bar as f32 * self.beat_ms()) as u64
    }
    /// The last bar from which `length` still fits before the music ends, moved by `shift` beats.
    fn leaves(&self, length: u64, shift: i16) -> u64 {
        let beats = self.beats();
        let end = beats.last().map_or(self.duration_ms, |b| (b.0 as u64 + self.beat_ms() as u64).min(self.duration_ms));
        let latest = end.saturating_sub(length);
        let at = match beats.iter().rposition(|b| b.1 && b.0 as u64 <= latest) {
            Some(n) => beats[n.saturating_add_signed(shift as isize).min(beats.len() - 1)].0 as u64,
            None => latest.saturating_add_signed((shift as f32 * self.beat_ms()) as i64),
        };
        at.min(self.duration_ms.saturating_sub(length))
    }
    /// The first bar, moved by `shift` beats.
    fn enters(&self, shift: i16) -> u64 {
        let beats = self.beats();
        match beats.iter().position(|b| b.1) {
            Some(n) => beats[n.saturating_add_signed(shift as isize).min(beats.len() - 1)].0 as u64,
            None => (shift.max(0) as f32 * self.beat_ms()) as u64,
        }
    }
}
/// How fast the second song has to play for its beats to fall on those of the first. Twice or half
/// the tempo falls on them too. `None` when they are too far apart to hide it.
fn matched(a: f32, b: f32) -> Option<f32> {
    let ratio = if a > 0. && b > 0. { a / b } else { return None };
    [1., 2., 0.5].into_iter().map(|k| ratio * k).find(|r| (0.92..=1.08).contains(r))
}
/// Whether the two songs have beat grids and a tempo ratio that can be matched.
pub fn beatmatchable(a: &Song, b: &Song) -> Option<f32> {
    matched(a.bpm, b.bpm).filter(|_| !a.beats().is_empty() && !b.beats().is_empty())
}

fn limit_ms(a: &Song, b: &Song) -> u64 {
    (a.duration_ms.min(b.duration_ms) / 5).min(35_000)
}

/// Whole bars that can be used without truncating the overlap.
pub fn bar_options(a: &Song, b: &Song) -> impl Iterator<Item = u8> {
    let limit = limit_ms(a, b);
    let durations = [2, 4, 8, 16].map(|n| (n, a.bars_ms(n)));
    durations.into_iter().filter_map(move |(n, length)| (250..=limit).contains(&length).then_some(n))
}
/// Two analyzed songs can swap bass even when their tempos are too far apart to sync.
fn auto(grids: bool) -> Transition {
    Transition {
        bars: if grids { 8 } else { 4 },
        eq: if grids { EqBlend::BassSwap } else { EqBlend::None },
        ..Default::default()
    }
}
/// Where and how `a` goes over into `b`. `None` when one of them is too short for it.
pub fn plan(a: &Song, b: &Song, chosen: Option<&Transition>) -> Option<Blend> {
    if chosen.is_some_and(|t| t.preset == Some(Preset::NoTransition)) {
        return None;
    }
    // The same tempo is no use without knowing where the beats are.
    let possible = beatmatchable(a, b);
    let beaten = chosen.map_or(true, |t| !matches!(t.beatmatch, Beatmatch::Off));
    let speed = possible.filter(|_| beaten);
    let t = chosen.copied().unwrap_or_else(|| auto(!a.beats().is_empty() && !b.beats().is_empty()));
    let bars = if speed.is_some() {
        bar_options(a, b).filter(|&n| n <= t.bars).last().unwrap_or(0)
    } else {
        0
    };
    // Keep the chosen bars for re-enabling beatmatching, independently of the free fade.
    let count = if bars > 0 { bars } else if !beaten { 4 } else { t.bars };
    let length_ms = a.bars_ms(count).min(limit_ms(a, b));
    let beat_ms = a.beat_ms();
    let (echo_ms, echo_cut) = match t.effect {
        FxStyle::EchoHalfCutEnd | FxStyle::DelayHalfCutEnd => ((beat_ms * 0.5) as u32, true),
        FxStyle::EchoHalfOutEnd => ((beat_ms * 0.5) as u32, false),
        FxStyle::Echo3QCutEnd | FxStyle::Delay3QCutEnd => ((beat_ms * 0.75) as u32, true),
        FxStyle::Echo3QOutEnd => ((beat_ms * 0.75) as u32, false),
        FxStyle::Echo1CutEnd => (beat_ms as u32, true),
        FxStyle::Echo1OutEnd => (beat_ms as u32, false),
        _ => (0, false),
    };
    let (reverb_amount, reverb_cut, reverb_centre) = match t.effect {
        FxStyle::ReverbOutCentre => (0.34, false, true),
        FxStyle::ReverbCutEnd => (0.34, true, false),
        FxStyle::ReverbOutEnd => (0.34, false, false),
        _ => (0., false, false),
    };
    let echo_amount = if echo_ms > 0 { 0.42 } else { 0. };
    let echo_feedback = if matches!(t.effect, FxStyle::DelayHalfCutEnd | FxStyle::Delay3QCutEnd) || echo_ms == 0 { 0. } else { 0.38 };
    let speed = speed.filter(|_| bars > 0).unwrap_or(1.);
    let heard = (length_ms as f64 * speed as f64).ceil() as u64;
    (length_ms >= 250).then(|| Blend {
        leave_ms: t.start_ms[0].unwrap_or_else(|| a.leaves(length_ms, t.shift[0])).min(a.duration_ms - length_ms),
        enter_ms: t.start_ms[1].unwrap_or_else(|| b.enters(t.shift[1])).min(b.duration_ms.saturating_sub(heard)),
        length_ms,
        bars,
        speed,
        volume: t.volume,
        eq: t.eq,
        filter: t.filter,
        loop_ms: (beat_ms * f32::from(t.looping.beats())).round() as u32,
        halve_loop: t.looping == LoopStyle::HalvingEnd,
        volume_out: t.volume_out_curve.unwrap_or_default(),
        volume_in: t.volume_in_curve.unwrap_or_default(),
        eq_out: t.eq_out_curve.unwrap_or_default(),
        eq_in: t.eq_in_curve.unwrap_or_default(),
        filter_out: t.filter_out_curve.unwrap_or_default(),
        filter_in: t.filter_in_curve.unwrap_or_default(),
        echo_ms,
        echo_amount,
        echo_feedback,
        echo_cut,
        reverb_amount,
        reverb_cut,
        reverb_centre,
    })
}

