import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Eye, EyeOff, Minus, Plus } from "lucide-react";
import type { LLMPrompt, PostProcessBinding } from "@/bindings";

import { Dropdown, SettingContainer } from "@/components/ui";
import { Button } from "../../ui/Button";
import { Input } from "../../ui/Input";
import { useSettings } from "../../../hooks/useSettings";
import { useOsType } from "../../../hooks/useOsType";
import { useShortcutCapture } from "../../../hooks/useShortcutCapture";
import { usePressAway } from "../../../hooks/usePressAway";
import { formatKeyCombination } from "../../../lib/utils/keyboard";

/** First three alphanumeric characters of a name, uppercased ("FR2EN" → "FR2").
 * Mirrors the Rust-side `derive_post_process_tag` default. */
const deriveTag = (name: string): string =>
  Array.from(name)
    .filter((c) => /[\p{L}\p{N}]/u.test(c))
    .slice(0, 3)
    .join("")
    .toUpperCase();

interface BindingRowProps {
  row: PostProcessBinding;
  prompts: LLMPrompt[];
  disabled: boolean;
  onChange: (row: PostProcessBinding) => void;
  onRemove: () => void;
}

/** One list row: shortcut recorder + prompt selector + 3-letter tag + overlay
 * visibility toggle + remove. */
const BindingRow: React.FC<BindingRowProps> = ({
  row,
  prompts,
  disabled,
  onChange,
  onRemove,
}) => {
  const { t } = useTranslation();
  const osType = useOsType();
  const shortcutRef = useRef<HTMLDivElement | null>(null);
  const { capturing, partial, start, cancel } = useShortcutCapture(
    row.id,
    osType,
    {
      onCommit: async (combo) => onChange({ ...row, binding: combo }),
    },
  );
  usePressAway(capturing, shortcutRef, cancel);

  // The tag field keeps a local draft and commits on blur, so typing three
  // letters doesn't re-register the shortcuts on every keystroke.
  const [draftTag, setDraftTag] = useState(row.tag);
  useEffect(() => {
    setDraftTag(row.tag);
  }, [row.tag]);

  const selectedPrompt = prompts.find((prompt) => prompt.id === row.prompt_id);

  // Every control has a fixed width so the rows form columns that line up
  // regardless of content or state — an unassigned row sits exactly under an
  // assigned one.
  return (
    <div className="flex items-center gap-2 min-w-0">
      {capturing ? (
        <div
          ref={shortcutRef}
          className="px-2 py-1 text-sm font-semibold border border-logo-primary bg-logo-primary/20 rounded-md w-[120px] overflow-hidden text-center whitespace-nowrap"
        >
          {partial
            ? formatKeyCombination(partial, osType)
            : t("settings.general.shortcut.pressKeys")}
        </div>
      ) : (
        <div
          className={`px-2 py-1 text-sm font-semibold rounded-md cursor-pointer transition-all duration-150 border text-center whitespace-nowrap w-[120px] overflow-hidden ${
            row.binding
              ? "bg-wash border-line-strong hover:bg-logo-primary/10 hover:border-logo-primary"
              : "text-ink-3 border-dashed border-line hover:border-logo-primary hover:text-text"
          }`}
          onClick={start}
          title={
            row.binding
              ? formatKeyCombination(row.binding, osType)
              : t("settings.postProcessing.bindings.record")
          }
        >
          {row.binding
            ? formatKeyCombination(row.binding, osType)
            : t("settings.postProcessing.bindings.unassigned")}
        </div>
      )}

      {/* Always rendered (invisible without a combination) so the cells to its
          right never shift between rows. */}
      <button
        type="button"
        aria-label={t("settings.postProcessing.bindings.clear")}
        title={t("settings.postProcessing.bindings.clear")}
        className={`flex items-center justify-center p-1.5 rounded-md border bg-wash transition-all duration-150 ${
          row.binding ? "" : "invisible"
        } ${
          disabled
            ? "opacity-50 cursor-not-allowed border-line text-ink-2"
            : "border-line-strong text-ink-2 hover:cursor-pointer hover:bg-error-wash hover:text-error hover:border-error"
        }`}
        onClick={() => onChange({ ...row, binding: "" })}
        disabled={disabled || !row.binding}
      >
        <Minus size={13} />
      </button>

      <Dropdown
        selectedValue={row.prompt_id}
        options={prompts.map((prompt) => ({
          value: prompt.id,
          label: prompt.name,
        }))}
        onSelect={(value) => {
          if (!value) return;
          const prompt = prompts.find((p) => p.id === value);
          // A tag left untouched follows its prompt: it is empty, or still the
          // default derived from the previous prompt's name. A tag the user
          // typed is kept, even one not yet committed (blur hasn't fired).
          const followsPrompt =
            draftTag === "" ||
            draftTag === deriveTag(selectedPrompt?.name ?? "");
          onChange({
            ...row,
            prompt_id: value,
            tag: followsPrompt ? deriveTag(prompt?.name ?? "") : draftTag,
          });
        }}
        placeholder={t("settings.postProcessing.prompts.selectPrompt")}
        disabled={disabled}
        className="w-[200px]"
      />

      <Input
        variant="compact"
        maxLength={3}
        value={draftTag}
        placeholder={deriveTag(selectedPrompt?.name ?? "")}
        aria-label={t("settings.postProcessing.bindings.tag")}
        onChange={(e) => setDraftTag(e.target.value.toUpperCase())}
        onBlur={() => {
          if (draftTag !== row.tag) onChange({ ...row, tag: draftTag });
        }}
        className="w-16 text-center"
        disabled={disabled}
      />

      <button
        type="button"
        aria-label={t(
          row.show_in_overlay
            ? "settings.postProcessing.bindings.hide"
            : "settings.postProcessing.bindings.show",
        )}
        title={t(
          row.show_in_overlay
            ? "settings.postProcessing.bindings.hide"
            : "settings.postProcessing.bindings.show",
        )}
        className={`p-1 rounded-md border border-transparent transition-all duration-150 ${
          disabled
            ? "opacity-50 cursor-not-allowed text-ink-3"
            : "hover:cursor-pointer hover:bg-logo-primary/20 hover:border-logo-primary"
        } ${row.show_in_overlay ? "text-logo-primary" : "text-ink-3"}`}
        onClick={() =>
          onChange({ ...row, show_in_overlay: !row.show_in_overlay })
        }
        disabled={disabled}
      >
        {row.show_in_overlay ? <Eye size={15} /> : <EyeOff size={15} />}
      </button>

      <button
        type="button"
        aria-label={t("settings.postProcessing.bindings.remove")}
        title={t("settings.postProcessing.bindings.remove")}
        className={`flex items-center justify-center p-1.5 rounded-md border bg-wash transition-all duration-150 ${
          disabled
            ? "opacity-50 cursor-not-allowed border-line text-ink-2"
            : "border-line-strong text-ink-2 hover:cursor-pointer hover:bg-error-wash hover:text-error hover:border-error"
        }`}
        onClick={onRemove}
        disabled={disabled}
      >
        <Minus size={13} />
      </button>
    </div>
  );
};

const PostProcessBindingsSettingsComponent: React.FC = () => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const rows = getSetting("post_process_bindings") || [];
  const prompts = getSetting("post_process_prompts") || [];
  const busy = isUpdating("post_process_bindings");

  const updateRows = (next: PostProcessBinding[]) =>
    updateSetting("post_process_bindings", next);

  const addRow = () => {
    const prompt = prompts[0];
    if (!prompt) return;
    updateRows([
      ...rows,
      {
        // The backend validates the prefix, deduplicates and persists ids.
        id: `post_process_binding_${Date.now()}`,
        binding: "",
        prompt_id: prompt.id,
        tag: deriveTag(prompt.name),
        show_in_overlay: true,
      },
    ]);
  };

  return (
    <SettingContainer
      title={t("settings.postProcessing.bindings.title")}
      description={t("settings.postProcessing.bindings.description")}
      descriptionMode="tooltip"
      layout="stacked"
      grouped={true}
    >
      <div className="space-y-2">
        {rows.map((row) => (
          <BindingRow
            key={row.id}
            row={row}
            prompts={prompts}
            disabled={busy}
            onChange={(next) =>
              updateRows(rows.map((r) => (r.id === row.id ? next : r)))
            }
            onRemove={() => updateRows(rows.filter((r) => r.id !== row.id))}
          />
        ))}
        {rows.length === 0 && (
          <div className="text-sm text-ink-3">
            {t("settings.postProcessing.bindings.empty")}
          </div>
        )}
        <div>
          <Button
            variant="secondary"
            size="md"
            onClick={addRow}
            disabled={busy || prompts.length === 0}
          >
            <Plus size={14} className="inline-block mr-1 -mt-0.5" />
            {t("settings.postProcessing.bindings.add")}
          </Button>
        </div>
      </div>
    </SettingContainer>
  );
};

export const PostProcessBindingsSettings = React.memo(
  PostProcessBindingsSettingsComponent,
);
PostProcessBindingsSettings.displayName = "PostProcessBindingsSettings";
