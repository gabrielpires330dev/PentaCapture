//! Modelos dos eventos da Live Client Data API (`/liveclientdata/eventdata`).

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct EventData {
    #[serde(rename = "Events", default)]
    pub events: Vec<RawEvent>,
}

/// Evento bruto como vem da API. Campos não usados são ignorados.
#[derive(Debug, Clone, Deserialize)]
pub struct RawEvent {
    #[serde(rename = "EventID")]
    pub id: u64,
    #[serde(rename = "EventName")]
    pub name: String,
    #[serde(rename = "EventTime")]
    pub time: f64,
    #[serde(rename = "KillerName", default)]
    pub killer: Option<String>,
    #[serde(rename = "VictimName", default)]
    pub victim: Option<String>,
    #[serde(rename = "KillStreak", default)]
    pub kill_streak: Option<u8>,
    /// Só em `GameEnd`: "Win" ou "Lose".
    #[serde(rename = "Result", default)]
    pub result: Option<String>,
}

/// Evento já interpretado e relevante para o motor.
#[derive(Debug, Clone, PartialEq)]
pub enum GameEvent {
    GameStart,
    GameEnd,
    ChampionKill { killer: String, victim: String },
    Multikill { killer: String, streak: u8 },
    Other,
}

impl RawEvent {
    pub fn parse(&self) -> GameEvent {
        match self.name.as_str() {
            "GameStart" => GameEvent::GameStart,
            "GameEnd" => GameEvent::GameEnd,
            "ChampionKill" => GameEvent::ChampionKill {
                killer: self.killer.clone().unwrap_or_default(),
                victim: self.victim.clone().unwrap_or_default(),
            },
            "Multikill" => GameEvent::Multikill {
                killer: self.killer.clone().unwrap_or_default(),
                streak: self.kill_streak.unwrap_or(0),
            },
            _ => GameEvent::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_api_payload() {
        let json = r#"{"Events":[
            {"EventID":0,"EventName":"GameStart","EventTime":0.03},
            {"EventID":1,"EventName":"ChampionKill","EventTime":300.5,"KillerName":"Me","VictimName":"Foe","Assisters":[]},
            {"EventID":2,"EventName":"Multikill","EventTime":305.1,"KillerName":"Me","KillStreak":2},
            {"EventID":3,"EventName":"DragonKill","EventTime":400.0,"KillerName":"Me","DragonType":"Fire","Stolen":"False","Assisters":[]}
        ]}"#;
        let data: EventData = serde_json::from_str(json).unwrap();
        assert_eq!(data.events.len(), 4);
        assert_eq!(data.events[0].parse(), GameEvent::GameStart);
        assert_eq!(
            data.events[2].parse(),
            GameEvent::Multikill { killer: "Me".into(), streak: 2 }
        );
        assert_eq!(data.events[3].parse(), GameEvent::Other);
    }
}
