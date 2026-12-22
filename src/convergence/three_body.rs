//! Conditions of a three-body study: three masses and one potential per pair.

use anyhow::{Result, ensure};
use serde::Deserialize;

use super::Inputs;

/// Element ID, visible label, full name and placeholder. The order is shared
/// by the form, `Settings::parse` and `Settings::values`.
pub const FIELDS: [(&str, &str, &str, &str); 20] = [
    ("three-m1", "입자 1 질량", "입자 1 질량", "필수 · 양수"),
    ("three-m2", "입자 2 질량", "입자 2 질량", "필수 · 양수"),
    ("three-m3", "입자 3 질량", "입자 3 질량", "필수 · 양수"),
    ("three-inverse12", "1/r", "입자 1–2의 1/r 계수", "0"),
    ("three-linear12", "r", "입자 1–2의 r 계수", "0"),
    ("three-square12", "r²", "입자 1–2의 r² 계수", "0"),
    ("three-inverse13", "1/r", "입자 1–3의 1/r 계수", "0"),
    ("three-linear13", "r", "입자 1–3의 r 계수", "0"),
    ("three-square13", "r²", "입자 1–3의 r² 계수", "0"),
    ("three-inverse23", "1/r", "입자 2–3의 1/r 계수", "0"),
    ("three-linear23", "r", "입자 2–3의 r 계수", "0"),
    ("three-square23", "r²", "입자 2–3의 r² 계수", "0"),
    ("three-min", "최소 폭", "최소 폭", "필수"),
    ("three-max", "최대 폭", "최대 폭", "필수"),
    ("three-energy-tol", "에너지 허용치", "에너지 허용치", "필수"),
    ("three-distance-tol", "거리 허용치", "거리 허용치", "필수"),
    ("three-energy-unit", "에너지 단위", "에너지 단위", "선택"),
    ("three-length-unit", "길이 단위", "길이 단위", "선택"),
    (
        "three-basis",
        "최대 기저 (30~200)",
        "최대 기저",
        "비우면 120",
    ),
    ("three-seed", "난수 시드", "난수 시드", "비우면 1"),
];

/// The first fields are the masses. The coefficients of each pair follow.
pub const PAIRS: [(&str, usize); 3] = [("입자 1–2", 3), ("입자 1–3", 6), ("입자 2–3", 9)];
pub const FIRST_SHARED: usize = 12;

/// What a mass field holds for a particle that stays at rest.
pub const INFINITE: &str = "무한대";

pub const CONFIRM_SYMMETRY: &str = "세 입자의 질량과 퍼텐셜이 모두 같습니다. 입자를 바꿔도 그대로인 대칭 공간 상태가 맞는지 확인하고, 시작 버튼 위에서 직접 선택하세요";

pub fn is_infinite(text: &str) -> bool {
    matches!(
        text.trim().to_lowercase().as_str(),
        INFINITE | "무한" | "inf" | "∞"
    )
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Potential {
    inverse: f64,
    linear: f64,
    square: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Potentials {
    #[serde(rename = "12")]
    p12: Potential,
    #[serde(rename = "13")]
    p13: Potential,
    #[serde(rename = "23")]
    p23: Potential,
}

/// `None` is an infinite mass.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Problem {
    masses: [Option<f64>; 3],
    potentials: Potentials,
}

impl Problem {
    pub fn parse(values: &[String; FIELDS.len()]) -> Result<Self> {
        let input = Inputs {
            values,
            names: FIELDS.map(|f| f.2),
        };
        let mut masses = [None; 3];
        for (i, mass) in masses.iter_mut().enumerate() {
            if !is_infinite(&values[i]) {
                *mass = Some(input.positive(i)?);
            }
        }
        ensure!(
            masses.iter().filter(|m| m.is_none()).count() <= 1,
            "질량은 한 입자만 무한대로 둘 수 있습니다"
        );
        let pair = |first: usize| -> Result<Potential> {
            let coefficient = |i: usize| input.number(i, Some(0.));
            let result = Potential {
                inverse: coefficient(first)?,
                linear: coefficient(first + 1)?,
                square: coefficient(first + 2)?,
            };
            for (i, value) in [(first + 1, result.linear), (first + 2, result.square)] {
                ensure!(value >= 0., "{}에 0 이상의 수를 입력하세요", FIELDS[i].2);
            }
            Ok(result)
        };
        Ok(Self {
            masses,
            potentials: Potentials {
                p12: pair(PAIRS[0].1)?,
                p13: pair(PAIRS[1].1)?,
                p23: pair(PAIRS[2].1)?,
            },
        })
    }

    /// Particles that the script treats as identical: none, two or all three.
    pub fn identical(&self) -> Vec<u8> {
        let [m1, m2, m3] = self.masses;
        let Potentials { p12, p13, p23 } = &self.potentials;
        match (
            m1 == m2 && p13 == p23,
            m1 == m3 && p12 == p23,
            m2 == m3 && p12 == p13,
        ) {
            (true, true, _) => vec![1, 2, 3],
            (true, ..) => vec![1, 2],
            (_, true, _) => vec![1, 3],
            (.., true) => vec![2, 3],
            _ => vec![],
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Shared<T> {
    energy: T,
    distance: T,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Basis {
    max_basis: u32,
    seed: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Settings {
    pub problem: Problem,
    pub spatially_symmetric: bool,
    r_min: f64,
    r_max: f64,
    tolerance: Shared<f64>,
    units: Shared<String>,
    settings: Basis,
}

impl Settings {
    /// `confirmed` is the problem for which the user accepted a symmetric state.
    pub fn parse(values: &[String; FIELDS.len()], confirmed: Option<&Problem>) -> Result<Self> {
        let input = Inputs {
            values,
            names: FIELDS.map(|f| f.2),
        };
        let problem = Problem::parse(values)?;
        let seed = values[19].trim();
        let result = Self {
            r_min: input.positive(12)?,
            r_max: input.positive(13)?,
            tolerance: Shared {
                energy: input.positive(14)?,
                distance: input.positive(15)?,
            },
            units: Shared {
                energy: input.unit(16)?,
                distance: input.unit(17)?,
            },
            settings: Basis {
                max_basis: input.integer(18, 120, 30..=200)?,
                seed: if seed.is_empty() {
                    1
                } else {
                    seed.parse()
                        .map_err(|_| anyhow::anyhow!("난수 시드에 정수를 입력하세요"))?
                },
            },
            spatially_symmetric: problem.identical().len() == 3,
            problem,
        };
        ensure!(
            result.r_min < result.r_max,
            "최소 폭은 최대 폭보다 작아야 합니다"
        );
        ensure!(
            !result.spatially_symmetric || confirmed == Some(&result.problem),
            CONFIRM_SYMMETRY
        );
        Ok(result)
    }

    pub fn values(&self) -> [String; FIELDS.len()] {
        let number = |value: f64| format!("{value:?}");
        let mass = |i: usize| self.problem.masses[i].map_or(INFINITE.into(), number);
        let Potentials { p12, p13, p23 } = &self.problem.potentials;
        [
            mass(0),
            mass(1),
            mass(2),
            number(p12.inverse),
            number(p12.linear),
            number(p12.square),
            number(p13.inverse),
            number(p13.linear),
            number(p13.square),
            number(p23.inverse),
            number(p23.linear),
            number(p23.square),
            number(self.r_min),
            number(self.r_max),
            number(self.tolerance.energy),
            number(self.tolerance.distance),
            self.units.energy.clone(),
            self.units.distance.clone(),
            self.settings.max_basis.to_string(),
            self.settings.seed.to_string(),
        ]
    }

    pub(super) fn arguments(&self) -> Vec<String> {
        const OPTIONS: [&str; FIELDS.len()] = [
            "m1",
            "m2",
            "m3",
            "inverse12",
            "linear12",
            "square12",
            "inverse13",
            "linear13",
            "square13",
            "inverse23",
            "linear23",
            "square23",
            "r-min",
            "r-max",
            "energy-tol",
            "distance-tol",
            "energy-unit",
            "length-unit",
            "max-basis",
            "seed",
        ];
        let mut values = self.values();
        for (value, mass) in values.iter_mut().zip(self.problem.masses) {
            if mass.is_none() {
                *value = "inf".into();
            }
        }
        OPTIONS
            .iter()
            .zip(values)
            .map(|(name, value)| format!("--{name}={value}"))
            .chain(
                self.spatially_symmetric
                    .then(|| "--spatially-symmetric".into()),
            )
            .collect()
    }

    pub(super) fn summary(&self) -> String {
        let values = self.values();
        let potential = |p: &Potential| {
            let terms: Vec<_> = [(p.inverse, "/r"), (p.linear, "r"), (p.square, "r²")]
                .into_iter()
                .filter(|(value, _)| *value != 0.)
                .map(|(value, power)| format!("{value:?}{power}"))
                .collect();
            if terms.is_empty() {
                "0".into()
            } else {
                terms.join(" + ")
            }
        };
        let Potentials { p12, p13, p23 } = &self.problem.potentials;
        format!(
            "질량 {}, {}, {}  ·  V₁₂ = {}  ·  V₁₃ = {}  ·  V₂₃ = {}  ·  처음 폭 {:?}~{:?}  ·  최대 기저 {}  ·  시드 {}",
            values[0],
            values[1],
            values[2],
            potential(p12),
            potential(p13),
            potential(p23),
            self.r_min,
            self.r_max,
            self.settings.max_basis,
            self.settings.seed
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn helium() -> [String; FIELDS.len()] {
        [
            "1",
            "1",
            "무한대",
            "1",
            "",
            "",
            "-2",
            "",
            "",
            "-2",
            "",
            "",
            "0.05",
            "10",
            "4e-3",
            "1e-2",
            "Eh",
            "a₀",
            "",
            "",
        ]
        .map(str::to_owned)
    }

    fn same() -> [String; FIELDS.len()] {
        [
            "1", "1", "1", "", "1", "", "", "1", "", "", "1", "", "0.1", "5", "1e-2", "1e-2", "",
            "", "40", "7",
        ]
        .map(str::to_owned)
    }

    #[test]
    fn conditions_keep_their_pair_and_the_infinite_mass() {
        let settings = Settings::parse(&helium(), None).unwrap();
        assert_eq!(
            settings.arguments(),
            [
                "--m1=1.0",
                "--m2=1.0",
                "--m3=inf",
                "--inverse12=1.0",
                "--linear12=0.0",
                "--square12=0.0",
                "--inverse13=-2.0",
                "--linear13=0.0",
                "--square13=0.0",
                "--inverse23=-2.0",
                "--linear23=0.0",
                "--square23=0.0",
                "--r-min=0.05",
                "--r-max=10.0",
                "--energy-tol=0.004",
                "--distance-tol=0.01",
                "--energy-unit=Eh",
                "--length-unit=a₀",
                "--max-basis=120",
                "--seed=1"
            ]
        );
        assert_eq!(Settings::parse(&settings.values(), None).unwrap(), settings);
        assert!(
            settings
                .summary()
                .starts_with("질량 1.0, 1.0, 무한대  ·  V₁₂ = 1.0/r")
        );
        assert!(Settings::parse(&Default::default(), None).is_err());
        for (field, value) in [
            (0, ""),
            (0, "0"),
            (0, "∞"),
            (1, "-1"),
            (2, "NaN"),
            (2, "1e999"),
            (3, "inf"),
            (4, "-1"),
            (11, "-0.1"),
            (12, "0"),
            (12, "10"),
            (13, ""),
            (14, "0"),
            (15, "x"),
            (17, "a\n0"),
            (18, "29"),
            (18, "201"),
            (19, "1.5"),
        ] {
            let mut input = helium();
            input[field] = value.into();
            assert!(
                Settings::parse(&input, None).is_err(),
                "{} accepted {value:?}",
                FIELDS[field].2
            );
        }
    }

    #[test]
    fn three_identical_particles_need_a_confirmation_of_this_problem() {
        let problem = |values: &[String; FIELDS.len()]| Problem::parse(values).unwrap();
        assert_eq!(problem(&helium()).identical(), [1, 2]);
        assert_eq!(problem(&same()).identical(), [1, 2, 3]);
        for (mass, pair) in [(0, [2, 3]), (1, [1, 3])] {
            let mut values = same();
            values[mass] = "2".into();
            assert_eq!(problem(&values).identical(), pair);
        }
        let mut values = same();
        values[4] = "2".into();
        assert_eq!(problem(&values).identical(), [1, 2]);
        values[7] = "3".into();
        assert!(problem(&values).identical().is_empty());

        let error = Settings::parse(&same(), None).unwrap_err();
        assert_eq!(error.to_string(), CONFIRM_SYMMETRY);
        let confirmed = problem(&same());
        let settings = Settings::parse(&same(), Some(&confirmed)).unwrap();
        assert_eq!(
            settings.arguments().last().unwrap(),
            "--spatially-symmetric"
        );
        // Other coefficients are another question.
        let mut changed = same();
        for i in [4, 7, 10] {
            changed[i] = "2".into();
        }
        assert!(Settings::parse(&changed, Some(&confirmed)).is_err());
        // A leftover confirmation is not passed on.
        let settings = Settings::parse(&helium(), Some(&confirmed)).unwrap();
        assert!(!settings.spatially_symmetric);
    }
}
