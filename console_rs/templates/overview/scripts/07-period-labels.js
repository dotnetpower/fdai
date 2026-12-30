// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

      function ovPeriodLabelKo(p) {
        const k = String(p || "").trim().toLowerCase();
        if (k === "1m") return "최근 1분";
        if (k === "15m") return "최근 15분";
        if (k === "1h") return "최근 1시간";
        if (k === "24h" || k === "1d") return "최근 24시간";
        if (k === "7d") return "최근 7일";
        if (k === "30d") return "최근 30일";
        if (k === "90d") return "최근 90일";
        return k ? `최근 ${k}` : "최근 30일";
      }

      const OV_NOT_MEASURED_KO = {
        forecast: "미래 예측(+5분)",
        cost_metrics: "비용 금액",
        attributed_cost_usd: "귀속 비용 금액",
        verified_savings: "청구 검증 절감액",
        verified_savings_usd: "청구 검증 절감액",
        prompt_cache_hit_rate: "프롬프트 캐시 적중률",
        mttr: "평균 복구시간",
        alert_precision: "알림 정밀도",
        chaos_rehearsal: "카오스 롤백 리허설",
        focus_cost_export: "Azure 비용 수집기",
        "focus-cost-export": "Azure 비용 수집기",
        llm_cost: "AI 모델 호출 비용",
      };

