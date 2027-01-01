//! Formulas for drawing waveforms: text such as `sin(w + 6 * y * sin(2 * w))`.

use std::f32::consts::{E, PI, TAU};

/// Longest formula in characters. It also bounds how deep it can be nested.
pub const MAX_FORMULA: usize = 200;

type OfOne = fn(f32) -> f32;
type OfTwo = fn(f32, f32) -> f32;

/// What a formula can use.
#[derive(Debug, Clone, Copy, Default)]
pub struct Place {
    /// Place in the cycle, 0 to 1.
    pub x: f32,
    /// Place among the frames, 0 (first) to 1 (last).
    pub y: f32,
    /// The sample that was there before.
    pub s: f32,
    /// Chance, -1 to 1.
    pub noise: f32,
}

/// A formula that has been understood.
#[derive(Debug, Clone)]
pub struct Formula(Part);

#[derive(Debug, Clone)]
enum Part {
    Number(f32),
    X,
    Y,
    S,
    Noise,
    Negative(Box<Part>),
    Two(char, Box<Part>, Box<Part>),
    One(OfOne, Box<Part>),
    Both(OfTwo, Box<Part>, Box<Part>),
}

const FUNCTIONS: [(&str, OfOne); 14] = [
    ("sin", f32::sin),
    ("cos", f32::cos),
    ("tan", f32::tan),
    ("asin", f32::asin),
    ("atan", f32::atan),
    ("tanh", f32::tanh),
    ("abs", f32::abs),
    ("sign", sign),
    ("sqrt", f32::sqrt),
    ("exp", f32::exp),
    ("log", f32::ln),
    ("floor", f32::floor),
    ("round", f32::round),
    ("fract", fract),
];
const FUNCTIONS_OF_TWO: [(&str, OfTwo); 3] =
    [("min", f32::min), ("max", f32::max), ("pow", f32::powf)];

fn sign(x: f32) -> f32 {
    if x == 0.0 {
        0.0
    } else {
        x.signum()
    }
}

/// Always from 0 to 1, also below 0.
fn fract(x: f32) -> f32 {
    x - x.floor()
}

impl Formula {
    /// Reads a formula, or says what is wrong with it.
    pub fn read(text: &str) -> Result<Self, String> {
        if text.chars().count() > MAX_FORMULA {
            return Err(format!("longer than {MAX_FORMULA} characters"));
        }
        let text: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
        let mut reader = Reader { text, at: 0 };
        let part = reader.compared()?;
        match reader.peek() {
            None => Ok(Self(part)),
            Some(c) => Err(format!("'{c}' does not fit here")),
        }
    }

    /// Its value. Can be infinite or no number at all, as with a division by 0.
    pub fn at(&self, place: Place) -> f32 {
        value(&self.0, &place)
    }
}

fn value(part: &Part, place: &Place) -> f32 {
    let of = |part: &Part| value(part, place);
    match part {
        Part::Number(n) => *n,
        Part::X => place.x,
        Part::Y => place.y,
        Part::S => place.s,
        Part::Noise => place.noise,
        Part::Negative(a) => -of(a),
        Part::One(function, a) => function(of(a)),
        Part::Both(function, a, b) => function(of(a), of(b)),
        Part::Two(sign, a, b) => {
            let (a, b) = (of(a), of(b));
            match sign {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => a / b,
                '%' => a - b * (a / b).floor(),
                '^' => a.powf(b),
                '<' => f32::from(u8::from(a < b)),
                _ => f32::from(u8::from(a > b)),
            }
        }
    }
}

struct Reader {
    text: Vec<char>,
    at: usize,
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    fn take(&mut self, wanted: &[char]) -> Option<char> {
        let c = self.peek().filter(|c| wanted.contains(c))?;
        self.at += 1;
        Some(c)
    }

    /// Everything of `next` with one of `signs` between, from left to right.
    fn row(
        &mut self,
        signs: &[char],
        next: fn(&mut Self) -> Result<Part, String>,
    ) -> Result<Part, String> {
        let mut all = next(self)?;
        while let Some(sign) = self.take(signs) {
            all = Part::Two(sign, all.into(), next(self)?.into());
        }
        Ok(all)
    }

    fn compared(&mut self) -> Result<Part, String> {
        self.row(&['<', '>'], Self::sum)
    }

    fn sum(&mut self) -> Result<Part, String> {
        self.row(&['+', '-'], Self::product)
    }

    fn product(&mut self) -> Result<Part, String> {
        self.row(&['*', '/', '%'], Self::signed)
    }

    fn signed(&mut self) -> Result<Part, String> {
        if self.take(&['-']).is_some() {
            return Ok(Part::Negative(self.signed()?.into()));
        }
        let base = self.single()?;
        if self.take(&['^']).is_some() {
            return Ok(Part::Two('^', base.into(), self.signed()?.into()));
        }
        Ok(base)
    }

    fn close(&mut self) -> Result<(), String> {
        self.take(&[')'])
            .map(|_| ())
            .ok_or("a ) is missing".to_owned())
    }

    fn while_fits(&mut self, fits: impl Fn(char) -> bool) -> String {
        let word: String = self.text[self.at..]
            .iter()
            .take_while(|c| fits(**c))
            .collect();
        self.at += word.chars().count();
        word
    }

    fn single(&mut self) -> Result<Part, String> {
        if self.take(&['(']).is_some() {
            let inside = self.compared()?;
            self.close()?;
            return Ok(inside);
        }
        let digits = self.while_fits(|c| c.is_ascii_digit() || c == '.');
        if !digits.is_empty() {
            let number = digits.parse();
            return number
                .map(Part::Number)
                .map_err(|_| format!("'{digits}' is no number"));
        }
        let name = self.while_fits(|c| c.is_ascii_alphabetic()).to_lowercase();
        if self.take(&['(']).is_some() {
            let first = self.compared()?;
            if let Some((_, function)) = FUNCTIONS.iter().find(|(n, _)| *n == name) {
                self.close()?;
                return Ok(Part::One(*function, first.into()));
            }
            let two = FUNCTIONS_OF_TWO.iter().find(|(n, _)| *n == name);
            let (_, function) = two.ok_or(format!("'{name}' is no function"))?;
            self.take(&[','])
                .ok_or(format!("{name} needs two numbers with a comma"))?;
            let second = self.compared()?;
            self.close()?;
            return Ok(Part::Both(*function, first.into(), second.into()));
        }
        Ok(match name.as_str() {
            "x" => Part::X,
            "y" => Part::Y,
            "s" => Part::S,
            "noise" => Part::Noise,
            "w" => Part::Two('*', Part::Number(TAU).into(), Part::X.into()),
            "pi" => Part::Number(PI),
            "e" => Part::Number(E),
            "" => {
                return Err(match self.peek() {
                    None => "something is missing at the end".to_owned(),
                    Some(c) => format!("'{c}' does not fit here"),
                })
            }
            _ => return Err(format!("'{name}' is unknown")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_calculated_in_the_usual_order() {
        let place = Place {
            x: 0.25,
            y: 0.5,
            s: -0.5,
            noise: 0.1,
        };
        for (text, wanted) in [
            ("1 + 2 * 3", 7.0),
            ("(1+2)*3", 9.0),
            ("8 - 4 - 2", 2.0),
            ("8 / 4 / 2", 1.0),
            ("-2 ^ 2", -4.0),
            ("2 ^ 3 ^ 2", 512.0),
            ("2 ^ -1", 0.5),
            ("2 * -3", -6.0),
            ("-1 % 4", 3.0),
            ("sin(w)", 1.0),
            ("X * 4 + y", 1.5),
            ("abs(s) + noise", 0.6),
            ("max(1, min(5, 3))", 3.0),
            ("x < y", 1.0),
            ("(x > y) * 2 - 1", -1.0),
            ("sign(x - 0.25)", 0.0),
            ("fract(-0.25)", 0.75),
            (".5", 0.5),
            ("cos(pi)", -1.0),
        ] {
            let found = Formula::read(text).unwrap().at(place);
            assert!((found - wanted).abs() < 1.0e-5, "{text} = {found}");
        }
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, part) in [
            ("", "missing"),
            ("1 +", "missing"),
            ("sin(w", ")"),
            ("sin w", "sinw"),
            ("foo(1)", "foo"),
            ("min(1)", "two numbers"),
            ("1.2.3", "no number"),
            ("2 x", "x"),
            ("1)", ")"),
            ("ä", "ä"),
        ] {
            let problem = Formula::read(text).unwrap_err();
            assert!(problem.contains(part), "{text}: {problem}");
        }
        assert!(Formula::read(&"(".repeat(MAX_FORMULA)).is_err());
        assert!(Formula::read(&"-".repeat(MAX_FORMULA + 1)).is_err());
    }
}
