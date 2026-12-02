/// 业务/API 层的十进制 ID：**非空**且仅 ASCII 数字（雪花 ID 的字符串形式）。
#[inline]
pub fn is_decimal_id_string(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}
