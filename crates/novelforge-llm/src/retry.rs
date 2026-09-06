//! 各 provider 共用的请求重试骨架。

const RETRY_BASE_DELAY_MS: u64 = 250;
const RETRY_MAX_DELAY_MS: u64 = 2_000;

/// 单次尝试的结果。
pub(crate) enum AttemptOutcome<T> {
    /// 尝试成功，携带结果并停止重试。
    Success(T),
    /// 尝试失败，记录错误后按退避序列继续重试。
    Retry(anyhow::Error),
    /// 尝试失败，记录错误后立即终止，不再重试（例如 4xx 客户端错误）。
    Abort(anyhow::Error),
}

/// 统一的重试循环：按 `0..=max_retries` 逐次执行尝试块，成功即返回
/// `(尝试序号, 结果)`；失败时记录最后一个错误，若仍有剩余次数则按
/// `retry_delay_ms` 的退避序列等待后重试。全部失败或 `Abort` 时返回
/// 最后一条错误。
///
/// 以宏而非泛型函数实现：尝试块内通常持有 `&mut dyn LlmStreamSink` 等
/// 本地借用，Rust 稳定版上 `FnMut` 闭包的 future 无法借用捕获变量、
/// `AsyncFnMut` 关联类型又无法表达 `Send`（`async_fn_traits` 未稳定），
/// 泛型函数无法通过 `#[async_trait]` 方法边界的 `Send` 检查；宏展开成
/// 普通循环后，借用与 `Send` 推导与手写循环完全一致。
macro_rules! execute_with_retry {
    ($max_retries:expr, |$index:ident| $attempt:block) => {{
        let max_retries: u8 = $max_retries;
        // 只在出现 Retry 后才被赋值；到达读取点（重试耗尽）前必然
        // 经过至少一次 Retry 分支，因此可以延迟初始化。
        #[allow(unused_assignments)]
        let mut last_error: Option<anyhow::Error> = None;
        let mut $index: u8 = 0;
        loop {
            match $attempt {
                $crate::retry::AttemptOutcome::Success(value) => {
                    break Ok(($index, value));
                }
                $crate::retry::AttemptOutcome::Retry(error) => {
                    last_error = Some(error);
                }
                $crate::retry::AttemptOutcome::Abort(error) => {
                    break Err(error);
                }
            }
            if $index < max_retries {
                tokio::time::sleep(std::time::Duration::from_millis(
                    $crate::retry::retry_delay_ms($index),
                ))
                .await;
            } else {
                break Err(last_error.unwrap_or_else(|| anyhow::anyhow!("provider request failed")));
            }
            $index += 1;
        }
    }};
}

pub(crate) use execute_with_retry;

pub fn retry_delay_ms(attempt: u8) -> u64 {
    let multiplier = 1_u64.checked_shl(attempt as u32).unwrap_or(u64::MAX);
    let base = RETRY_BASE_DELAY_MS
        .saturating_mul(multiplier)
        .min(RETRY_MAX_DELAY_MS);
    // Add jitter: ±25% of base delay to avoid thundering herd
    let jitter = (base as f64 * 0.25) as u64;
    let min = base.saturating_sub(jitter).max(50);
    let max = base.saturating_add(jitter);
    // Use attempt and base as a deterministic-but-varied seed
    let mixed = base
        .wrapping_add(attempt as u64)
        .wrapping_mul(6364136223846793005);
    min + (mixed % (max - min + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delays_increase_and_are_bounded() {
        // Delays include ±25% jitter, so we check approximate ranges
        let d0 = retry_delay_ms(0);
        assert!(
            (180..=320).contains(&d0),
            "attempt 0: {d0} not in [180, 320]"
        );
        let d1 = retry_delay_ms(1);
        assert!(
            (370..=630).contains(&d1),
            "attempt 1: {d1} not in [370, 630]"
        );
        let d2 = retry_delay_ms(2);
        assert!(
            (750..=1_250).contains(&d2),
            "attempt 2: {d2} not in [750, 1250]"
        );
        let d3 = retry_delay_ms(3);
        assert!(
            (1_500..=2_500).contains(&d3),
            "attempt 3: {d3} not in [1500, 2500]"
        );
        let d8 = retry_delay_ms(8);
        assert!(
            (1_500..=2_500).contains(&d8),
            "attempt 8: {d8} not in [1500, 2500]"
        );
    }

    #[tokio::test]
    async fn execute_with_retry_returns_first_success_with_attempt_index() {
        let mut calls = Vec::new();
        let (attempt, value) = execute_with_retry!(3, |index| {
            calls.push(index);
            if index < 2 {
                AttemptOutcome::Retry(anyhow::anyhow!("transient {index}"))
            } else {
                AttemptOutcome::Success(index * 10)
            }
        })
        .unwrap();

        assert_eq!(attempt, 2);
        assert_eq!(value, 20);
        assert_eq!(calls, vec![0, 1, 2]);
    }

    #[tokio::test]
    async fn execute_with_retry_stops_after_abort() {
        let mut calls = Vec::new();
        let error = execute_with_retry!(3, |index| {
            calls.push(index);
            AttemptOutcome::<()>::Abort(anyhow::anyhow!("permanent {index}"))
        })
        .unwrap_err();

        assert!(error.to_string().contains("permanent 0"));
        assert_eq!(calls, vec![0]);
    }

    #[tokio::test]
    async fn execute_with_retry_exhausts_attempts_and_reports_last_error() {
        let mut calls = Vec::new();
        let error = execute_with_retry!(2, |index| {
            calls.push(index);
            AttemptOutcome::<()>::Retry(anyhow::anyhow!("transient {index}"))
        })
        .unwrap_err();

        assert!(error.to_string().contains("transient 2"));
        assert_eq!(calls, vec![0, 1, 2]);
    }

    #[tokio::test]
    async fn execute_with_retry_without_retries_reports_first_error() {
        let mut calls = Vec::new();
        let error = execute_with_retry!(0, |index| {
            calls.push(index);
            AttemptOutcome::<()>::Retry(anyhow::anyhow!("transient {index}"))
        })
        .unwrap_err();

        assert!(error.to_string().contains("transient 0"));
        assert_eq!(calls, vec![0]);
    }
}
