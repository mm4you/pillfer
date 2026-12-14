#[derive(Clone, Default, Debug)]
pub struct Drive {
    pub letter: char,
    pub used: u64,
    pub total: u64,
    pub temp: Option<i16>,
    pub solid: Option<bool>,
}

#[derive(Clone, Default, Debug)]
pub struct Stats {
    pub cpu: Option<f64>,
    pub gpu: Option<f64>,
    pub cpu_temp: Option<i16>,
    pub gpu_temp: Option<i16>,
    pub memory: Option<(u64, u64)>,
    pub network: Option<(f64, f64)>,
    pub drives: Vec<Drive>,
}

impl Stats {
    pub fn high_memory(&self) -> bool {
        self.memory
            .is_some_and(|(used, total)| total > 0 && used as f64 / total as f64 >= 0.90)
    }
}
