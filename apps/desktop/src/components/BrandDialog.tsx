import { useState } from "react";
import { useTranslation } from "react-i18next";
import { commands } from "../bindings";
import { saveBrand, useBrand } from "../lib/brand";
import Dialog from "./Dialog";

/** E14: sửa theme thương hiệu — tối đa 8 màu + font mặc định cho chữ mới. */
export default function BrandDialog(props: { onClose: () => void }) {
  const { t } = useTranslation();
  const brand = useBrand();
  const [colors, setColors] = useState<string[]>(brand.colors);
  const [font, setFont] = useState(brand.font);
  const [logo, setLogo] = useState<string | null>(brand.logo ?? null);
  return (
    <Dialog
      title={t("brand.title")}
      onClose={props.onClose}
      actions={
        <>
          <button onClick={props.onClose}>{t("common.cancel")}</button>
          <button
            className="primary"
            onClick={async () => {
              await saveBrand({ colors, font, logo });
              props.onClose();
            }}
          >
            {t("brand.save")}
          </button>
        </>
      }
    >
      <div className="stack">
        <span>{t("brand.colors")}</span>
        <div className="row wrap brand-colors">
          {colors.map((c, i) => (
            <span key={i} className="row">
              <input
                type="color"
                value={c}
                aria-label={t("brand.color", { n: i + 1 })}
                onChange={(e) => setColors(colors.map((x, j) => (j === i ? e.target.value.toUpperCase() : x)))}
              />
              <button className="tb" title={t("brand.removeColor")} onClick={() => setColors(colors.filter((_, j) => j !== i))}>
                ✕
              </button>
            </span>
          ))}
          {colors.length < 8 && <button onClick={() => setColors([...colors, "#FFFFFF"])}>{t("brand.addColor")}</button>}
        </div>
        <label className="field">
          <span>{t("brand.font")}</span>
          <input value={font} maxLength={80} placeholder="Segoe UI" onChange={(e) => setFont(e.target.value)} />
        </label>
        {/* E21 (v2): logo thương hiệu — gợi ý sẵn ở "Thương hiệu cho video". */}
        <div className="row wrap">
          <span>{t("brand.logo")}:</span>
          <span className="muted small ellipsis">{logo ? logo.split(/[\\/]/).pop() : t("brand.noLogo")}</span>
          <button onClick={async () => setLogo((await commands.pickBrandFile(false)) ?? logo)}>{t("brand.pickLogo")}</button>
          {logo && (
            <button className="tb" title={t("brand.removeLogo")} onClick={() => setLogo(null)}>
              ✕
            </button>
          )}
        </div>
        <p className="muted small">{t("brand.hint")}</p>
      </div>
    </Dialog>
  );
}
