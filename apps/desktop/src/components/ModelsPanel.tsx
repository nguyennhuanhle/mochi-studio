import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { commands, type ModelStatus } from "../bindings";
import { formatBytes } from "../lib/recorder";

/** S09 (v2): model AI đã tải về máy — dung lượng, giấy phép, xóa từng model. Tải mới đi qua từng tính năng. */
export default function ModelsPanel() {
  const { t } = useTranslation();
  const [models, setModels] = useState<ModelStatus[]>([]);
  const [error, setError] = useState<string | null>(null);
  const refresh = () => commands.modelsList().then(setModels);
  useEffect(() => {
    refresh();
  }, []);
  const installed = models.filter((m) => m.installed);
  return (
    <section className="cache-panel">
      <h3 style={{ margin: "0 0 6px" }}>{t("models.title")}</h3>
      {installed.length === 0 && <p className="muted small">{t("models.none")}</p>}
      <ul className="plain-list">
        {installed.map((m) => (
          <li key={m.info.id} className="row small">
            <span>
              {t(`models.feature_${m.info.feature}`)} · <code>{m.info.id}</code> · {formatBytes(m.bytes)} · {m.info.license}
            </span>
            <span style={{ flex: 1 }} />
            <button
              onClick={async () => {
                const r = await commands.modelsRemove(m.info.id);
                setError(r.status === "error" ? r.error : null);
                refresh();
              }}
            >
              {t("models.remove")}
            </button>
          </li>
        ))}
      </ul>
      {error && <p className="warn small">{error}</p>}
      <p className="muted small" style={{ margin: "4px 0 0" }}>
        {t("models.note")}
      </p>
    </section>
  );
}
