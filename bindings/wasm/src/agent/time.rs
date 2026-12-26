//! Time on the agent's face. An agent writes and reads every time and duration as a JSON number of
//! seconds of the composition, and a frame rate as `{numerator, denominator}`. Kition converts at the agent boundary (kition-sdk `tools::time`): the members the
//! offered commands mark `"unit": "tick"` ([`schema`]) reach the kit as ticks, and the times their
//! answers mark go back as seconds, as do the times `kit.json` `agent.details` marks in
//! `motion_inspect`'s details. What Kition does not convert, the kit writes with the same shared
//! conversion (`kition_kit::kdm::tick::Tick::seconds_value`): a time-valued property's value
//! ([`seconds`]) and a preview's `target` ([`from_seconds`]).

use kition_media_time::{FrameRate, Tick};
use serde_json::{Value, json};

/// A time member's schema node: ticks for the kit, seconds for the agent (Kition shows and takes
/// it as a number of seconds).
pub fn schema(description: &str) -> Value {
    json!({ "type": "integer", "unit": "tick", "description": format!("{description}, in seconds of the composition (it snaps to its frames)") })
}

/// A duration member's schema node.
pub fn duration_schema(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 0, "unit": "tick", "description": format!("{description}, in seconds") })
}

/// A time member `member` of an agent's step, as Kition hands it over: a whole number of ticks.
pub fn time_of(value: &Value, member: &str) -> Result<Tick, String> {
    value.as_i64().map(Tick).ok_or_else(|| format!("`{member}` is a time: a number of seconds of the composition (`2.5`); got {value}"))
}

/// A duration member, 0 or more.
pub fn duration_of(value: &Value, member: &str) -> Result<Tick, String> {
    match time_of(value, member)? {
        t if t.0 >= 0 => Ok(t),
        _ => Err(format!("`{member}` is a duration: a number of seconds, 0 or more")),
    }
}

/// `tick` as an agent reads it where Kition does not convert (a time-valued property): the shortest
/// decimal number of seconds that reads back as the same tick.
pub fn seconds(tick: Tick) -> Value {
    kition_kit::kdm::tick::Tick::new(tick.0).map_or(Value::Null, |t| t.seconds_value())
}

/// Seconds an agent wrote where Kition does not convert (a preview's `target`), as the nearest
/// tick, exactly from the decimal.
pub fn from_seconds(value: &Value, member: &str) -> Result<Tick, String> {
    match kition_kit::kdm::tick::Tick::from_seconds_value(value) {
        Ok(t) => Ok(Tick(t.ticks())),
        // The shared refusal of a number, one too large, gives the limit in ticks.
        Err(_) if value.is_number() => Err(format!("`{member}`: {value} s is past the longest time there is, about 9.85 hours")),
        Err(why) => Err(format!("`{member}`: {why}")),
    }
}

/// `frameRate` as an agent writes it: `{numerator, denominator}` (kition-sdk `kdm.FrameRate`); a number or any
/// other form is refused with both examples.
pub fn frame_rate_of(value: &Value, member: &str) -> Result<FrameRate, String> {
    let rate = kition_kit::kdm::time::FrameRate::from_value(value).map_err(|why| format!("`{member}`: {why}"))?;
    Ok(FrameRate::new(i64::from(rate.numerator), i64::from(rate.denominator)))
}

/// A frame rate as an agent reads it.
pub fn frame_rate(rate: FrameRate) -> Value {
    json!({ "numerator": rate.num, "denominator": rate.den })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A time line longer than 74 minutes reads every frame back as the same tick (F2).
    #[test]
    fn a_two_hour_time_line_reads_back_each_frame_as_the_same_tick() {
        for rate in [FrameRate::new(30, 1), FrameRate::new(30000, 1001), FrameRate::new(24000, 1001), FrameRate::new(25, 1)] {
            let last = rate.frame_at(Tick(2 * 3600 * kition_media_time::TICKS_PER_SECOND));
            for n in (last - 2000..=last).chain(0..50) {
                let tick = rate.tick_of(n);
                let read = seconds(tick);
                assert_eq!(from_seconds(&read, "time"), Ok(tick), "frame {n} at {rate:?}: {read}");
            }
        }
        assert_eq!(seconds(Tick(381_024_000_000)), json!(1.5));
        assert_eq!(seconds(Tick(508_032_000_000)), json!(2));
    }

    #[test]
    fn a_frame_rate_is_num_over_den_and_a_number_is_refused_with_both_examples() {
        let error = frame_rate_of(&json!(29.97), "frameRate").err().unwrap_or_default();
        assert!(error.contains("30000") && error.contains("\"numerator\": 30,"), "{error}");
        assert_eq!(
            frame_rate_of(&json!({ "numerator": 30000, "denominator": 1001 }), "frameRate").map(frame_rate),
            Ok(json!({ "numerator": 30000, "denominator": 1001 }))
        );
        assert!(time_of(&json!({ "seconds": 2 }), "start").is_err());
    }
}
