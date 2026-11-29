//! 查询天气：城市（可选）→ 坐标 → Open-Meteo 当前天气。
//! 不依赖 API Key；查询失败只返回错误，不编造温度。

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Serialize)]
pub struct WeatherOut {
    pub text: String,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("网络初始化失败：{e}"))
}

fn wmo_text(code: u64) -> &'static str {
    match code {
        0 => "晴",
        1 => "大致晴朗",
        2 => "局部多云",
        3 => "阴",
        45 | 48 => "雾",
        51 | 53 | 55 => "毛毛雨",
        56 | 57 => "冻毛毛雨",
        61 | 63 | 65 => "雨",
        66 | 67 => "冻雨",
        71 | 73 | 75 => "雪",
        77 => "米雪",
        80 | 81 | 82 => "阵雨",
        85 | 86 => "阵雪",
        95 => "雷阵雨",
        96 | 99 => "雷阵雨伴冰雹",
        _ => "未知天气",
    }
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

async fn geocode(c: &reqwest::Client, city: &str) -> Result<(f64, f64, String), String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=zh&format=json",
        urlencoding(city.trim())
    );
    let v: Value = c
        .get(url)
        .send()
        .await
        .map_err(|e| format!("城市查询失败：{e}"))?
        .json()
        .await
        .map_err(|e| format!("城市数据解析失败：{e}"))?;
    let first = v
        .get("results")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| format!("找不到城市：{city}"))?;
    let lat = num(first, "latitude").ok_or("城市缺少纬度")?;
    let lon = num(first, "longitude").ok_or("城市缺少经度")?;
    let name = first
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(city)
        .to_string();
    Ok((lat, lon, name))
}

async fn located(c: &reqwest::Client) -> Result<(f64, f64, String), String> {
    let v: Value = c
        .get("https://ipwho.is/")
        .send()
        .await
        .map_err(|e| format!("定位失败：{e}"))?
        .json()
        .await
        .map_err(|e| format!("定位数据解析失败：{e}"))?;
    if v.get("success").and_then(Value::as_bool) == Some(false) {
        return Err("定位服务返回失败".into());
    }
    let lat = num(&v, "latitude").ok_or("定位缺少纬度")?;
    let lon = num(&v, "longitude").ok_or("定位缺少经度")?;
    let city = v
        .get("city")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("当前位置")
        .to_string();
    Ok((lat, lon, city))
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match *b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub async fn fetch(city: &str) -> Result<WeatherOut, String> {
    let c = client()?;
    let (lat, lon, label) = if city.trim().is_empty() {
        located(&c).await?
    } else {
        geocode(&c, city).await?
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat}&longitude={lon}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&timezone=auto"
    );
    let v: Value = c
        .get(url)
        .send()
        .await
        .map_err(|e| format!("天气查询失败：{e}"))?
        .json()
        .await
        .map_err(|e| format!("天气数据解析失败：{e}"))?;
    let cur = v.get("current").ok_or("天气数据缺少 current")?;
    let temp = num(cur, "temperature_2m").ok_or("天气缺少温度")?;
    let feel = num(cur, "apparent_temperature").unwrap_or(temp);
    let hum = num(cur, "relative_humidity_2m").unwrap_or(0.0);
    let wind = num(cur, "wind_speed_10m").unwrap_or(0.0);
    let code = num(cur, "weather_code").unwrap_or(0.0) as u64;
    Ok(WeatherOut {
        text: format!(
            "{label} {} {temp:.1}°C（体感 {feel:.1}°C，湿度 {hum:.0}%，风速 {wind:.1} km/h）",
            wmo_text(code)
        ),
    })
}
