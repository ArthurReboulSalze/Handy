/** MoaWee: the user's own server for transcription, translation and chat. */
export const MOAWEE_NAME = "MoaWee";

/** The post-processing provider backed by the MoaWee server. */
export const MOAWEE_PROVIDER_ID = "moawee";

/** The transcription models the server offers; one for now. */
export const MOAWEE_TRANSCRIPTION_MODELS = [
  { value: "transcription", label: "Cohere Transcribe 2 Nano" },
];

export const MOAWEE_ADDRESS_PLACEHOLDER = "http://192.168.1.40:8884";

/** What Cohere Transcribe 2 Nano hears. It can't detect the language, so the
 * server falls back to French when none is chosen. */
export const MOAWEE_LANGUAGES = [
  "fr",
  "en",
  "de",
  "es",
  "it",
  "nl",
  "pl",
  "pt",
  "el",
  "ar",
  "ja",
  "ko",
  "zh",
  "vi",
];
export const MOAWEE_DEFAULT_LANGUAGE = "fr";
