import React, { useEffect, useState } from "react";
import { Input } from "../ui/Input";
import { useSettings } from "../../hooks/useSettings";
import { MOAWEE_ADDRESS_PLACEHOLDER } from "@/lib/moawee";

interface MoaWeeAddressFieldProps {
  className?: string;
}

/** The MoaWee server address: one setting, for dictation and post-processing. */
export const MoaWeeAddressField: React.FC<MoaWeeAddressFieldProps> = ({
  className = "",
}) => {
  const { getSetting, updateSetting, refreshSettings, isUpdating } =
    useSettings();
  const address = getSetting("remote_transcription_base_url") || "";
  const [draft, setDraft] = useState(address);

  useEffect(() => {
    setDraft(address);
  }, [address]);

  const save = async () => {
    const trimmed = draft.trim();
    if (!trimmed || trimmed === address) {
      setDraft(address);
      return;
    }
    await updateSetting("remote_transcription_base_url", trimmed);
    // The post-processing provider follows the address on the Rust side.
    await refreshSettings();
  };

  return (
    <Input
      type="text"
      variant="compact"
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => void save()}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
      }}
      placeholder={MOAWEE_ADDRESS_PLACEHOLDER}
      disabled={isUpdating("remote_transcription_base_url")}
      className={`min-w-0 ${className}`}
    />
  );
};
