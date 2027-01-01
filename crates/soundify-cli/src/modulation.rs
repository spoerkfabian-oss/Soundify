//! What moves the knobs, as people and assistants write it.

use anyhow::{ensure, Context, Result};
use serde_json::{json, Map, Value};
use soundify_dsp::{LfoPoint, LfoShape, ModSource, LFO_COUNT, MAX_LFO_POINTS, MAX_ROUTES};
use soundify_model::{source_key, Assignment, ParamId};
use soundify_remote::TEMPO_RANGE;

use crate::session::Sound;

/// Help for the argument `assignments`.
pub const ASSIGNMENTS: &str = "The whole list, replacing the one there; [] removes all. Each \
    {\"source\": \"lfo_1\", \"target\": key of a parameter, \"depth\": -1 to 1 as a part of the knob's \
    whole way (0.25), \"bipolar\": move to both sides (default: LFOs and note), \"on\": true, \"via\": a second source \
    that decides how much of the way is gone (none), \"curve\": -1 to 1, above 0 the way starts slowly \
    (0, straight)}. Sources: env_1 \
    (the volume envelope) to env_4, lfo_1 to lfo_10, velocity, note, mod_wheel, aftertouch, random (one value per note), macro_1 to macro_8";
/// Help for the argument `lfo_shapes`.
pub const SHAPES: &str =
    "Drawn shapes for some LFOs: {\"lfo_1\": [[time, value, bend], ...]} with 2 \
    to 24 points, time and value from 0 to 1, bend from -1 to 1 (0, straight)";

/// Without the digits that only come from the shorter number format of the engine.
fn short(value: f32) -> f64 {
    (f64::from(value) * 10_000.0).round() / 10_000.0
}

/// The modulation of a sound. Its parts can be given to [`read`] again.
pub fn describe(sound: &Sound) -> Result<Value> {
    let matrix = sound.matrix()?;
    let assignments: Vec<_> = matrix
        .assignments()
        .iter()
        .map(|a| {
            let mut entry = json!({
                "source": source_key(a.source),
                "target": a.target.spec().key,
                "depth": short(a.depth),
                "bipolar": a.bipolar,
                "on": a.enabled,
            });
            if let Some(via) = a.via {
                entry["via"] = source_key(via).into();
            }
            if a.curve != 0.0 {
                entry["curve"] = short(a.curve).into();
            }
            entry
        })
        .collect();
    let shapes: Map<_, _> = (0..LFO_COUNT)
        .map(|i| {
            let shape = matrix.shape(i);
            let points = shape
                .points()
                .iter()
                .map(|p| json!([short(p.x), short(p.y), short(p.bend)]));
            (source_key(ModSource::Lfo(i)), points.collect())
        })
        .collect();
    Ok(json!({"assignments": assignments, "lfo_shapes": shapes, "tempo": short(sound.tempo)}))
}

/// Reads the arguments as `matrix` and `tempo` for the app, starting from the sound there.
pub fn read(sound: &Sound, arguments: &Value) -> Result<Value> {
    let (assignments, shapes) = (&arguments["assignments"], &arguments["lfo_shapes"]);
    let tempo = &arguments["tempo"];
    let mut command = json!({});
    if !assignments.is_null() || !shapes.is_null() {
        let matrix = sound.matrix()?;
        if let Some(list) = assignments.as_array() {
            ensure!(
                list.len() <= MAX_ROUTES,
                "more than {MAX_ROUTES} assignments"
            );
            let list = list
                .iter()
                .enumerate()
                .map(|(i, a)| read_assignment(a).with_context(|| format!("assignment {}", i + 1)))
                .collect::<Result<Vec<_>>>()?;
            matrix.edit(|all| *all = list);
        }
        for (name, points) in shapes.as_object().into_iter().flatten() {
            let lfo = (0..LFO_COUNT).find(|i| source_key(ModSource::Lfo(*i)) == *name);
            let lfo = lfo.with_context(|| format!("there is no LFO '{name}'"))?;
            matrix.set_shape(lfo, read_shape(points).context(name.clone())?);
        }
        command["matrix"] = json!(matrix.save());
    }
    if !tempo.is_null() {
        let fits = tempo.as_f64().is_some_and(|t| TEMPO_RANGE.contains(&t));
        ensure!(fits, "tempo must be 20 to 400");
        command["tempo"] = tempo.clone();
    }
    let given = command.as_object().is_some_and(|c| !c.is_empty());
    ensure!(given, "give assignments, lfo_shapes or tempo");
    Ok(command)
}

fn read_assignment(value: &Value) -> Result<Assignment> {
    let fields = value.as_object().context("it must be an object")?;
    for name in fields.keys() {
        const FIELDS: [&str; 7] = ["source", "target", "depth", "bipolar", "on", "via", "curve"];
        ensure!(
            FIELDS.contains(&name.as_str()),
            "'{name}' is not one of: {}",
            FIELDS.join(", ")
        );
    }
    let name = |field: &str| value[field].as_str().unwrap_or_default();
    let find = |field: &str| {
        let source = ModSource::all().find(|s| source_key(*s) == name(field));
        source.with_context(|| {
            let all: Vec<_> = ModSource::all().map(source_key).collect();
            format!("{field} must be one of: {}", all.join(", "))
        })
    };
    let source = find("source")?;
    let target = ParamId::all().find(|id| id.spec().key == name("target"));
    let target = target.context("target must be the key of a parameter (see list_parameters)")?;
    ensure!(
        target.part().is_some(),
        "'{}' cannot be modulated (see can_be_modulated in list_parameters)",
        target.spec().key
    );
    let mut assignment = Assignment::new(source, target);
    let switch = |field: &str, to: &mut bool| match &value[field] {
        Value::Null => Ok(()),
        given => {
            *to = given
                .as_bool()
                .with_context(|| format!("{field} must be true or false"))?;
            anyhow::Ok(())
        }
    };
    switch("bipolar", &mut assignment.bipolar)?;
    switch("on", &mut assignment.enabled)?;
    if !value["depth"].is_null() {
        assignment.depth = number(&value["depth"], -1.0).context("depth")?;
    }
    if !value["curve"].is_null() {
        assignment.curve = number(&value["curve"], -1.0).context("curve")?;
    }
    if !value["via"].is_null() {
        assignment.via = Some(find("via")?);
    }
    Ok(assignment)
}

fn read_shape(points: &Value) -> Result<LfoShape> {
    let points = points.as_array().context("it must be a list of points")?;
    ensure!(
        (2..=MAX_LFO_POINTS).contains(&points.len()),
        "it needs 2 to {MAX_LFO_POINTS} points"
    );
    let points = points
        .iter()
        .map(|p| {
            let fields = p.as_array().filter(|p| (2..=3).contains(&p.len()));
            let fields = fields.context("a point is [time, value] or [time, value, bend]")?;
            Ok(LfoPoint {
                x: number(&fields[0], 0.0)?,
                y: number(&fields[1], 0.0)?,
                bend: fields.get(2).map_or(Ok(0.0), |b| number(b, -1.0))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(LfoShape::new(&points))
}

fn number(value: &Value, low: f64) -> Result<f32> {
    let number = value.as_f64().filter(|n| (low..=1.0).contains(n));
    let number = number.with_context(|| format!("{value} is not a number from {low} to 1"))?;
    Ok(number as f32)
}
