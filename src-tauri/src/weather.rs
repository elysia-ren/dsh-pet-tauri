//! 查询天气：优先用 UAPI（国内、按真实出口 IP 定位），失败再回落 Open-Meteo。
//! 不依赖 API Key；查询失败只返回错误，不编造温度。

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Serialize)]
pub struct WeatherOut {
    pub city: String,
    pub summary: String,
    pub temp: f64,
    pub feel: f64,
    pub humidity: f64,
    pub wind: String,
    pub text: String,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("网络初始化失败：{e}"))
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

async fn from_uapi(c: &reqwest::Client) -> Option<WeatherOut> {
    let v: Value = c
        .get("https://uapis.cn/api/v1/misc/weather?extended=true")
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let city = v
        .get("city")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| v.get("province").and_then(Value::as_str))
        .unwrap_or("当前位置")
        .to_string();
    let summary = v.get("weather").and_then(Value::as_str)?.to_string();
    let temp = num(&v, "temperature")?;
    let feel = num(&v, "feels_like").unwrap_or(temp);
    let humidity = num(&v, "humidity").unwrap_or(0.0);
    let wind = format!(
        "{}{}",
        v.get("wind_direction").and_then(Value::as_str).unwrap_or(""),
        v.get("wind_power").and_then(Value::as_str).unwrap_or("")
    );
    let wind = if wind.is_empty() { "—".into() } else { wind };
    Some(WeatherOut {
        text: format!("{city} {summary} {temp:.1}°C"),
        city,
        summary,
        temp,
        feel,
        humidity,
        wind,
    })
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

async fn from_open_meteo(c: &reqwest::Client) -> Result<WeatherOut, String> {
    let loc: Value = c
        .get("https://ipwho.is/")
        .send()
        .await
        .map_err(|e| format!("定位失败：{e}"))?
        .json()
        .await
        .map_err(|e| format!("定位数据解析失败：{e}"))?;
    let lat = num(&loc, "latitude").ok_or("定位缺少纬度")?;
    let lon = num(&loc, "longitude").ok_or("定位缺少经度")?;
    let city = loc
        .get("city")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("当前位置")
        .to_string();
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
    let humidity = num(cur, "relative_humidity_2m").unwrap_or(0.0);
    let wind = num(cur, "wind_speed_10m").unwrap_or(0.0);
    let summary = wmo_text(num(cur, "weather_code").unwrap_or(0.0) as u64).to_string();
    Ok(WeatherOut {
        text: format!("{city} {summary} {temp:.1}°C"),
        city,
        summary,
        temp,
        feel,
        humidity,
        wind: format!("{wind:.1} km/h"),
    })
}

pub async fn fetch() -> Result<WeatherOut, String> {
    let c = client()?;
    if let Some(out) = from_uapi(&c).await {
        return Ok(out);
    }
    from_open_meteo(&c).await
}
