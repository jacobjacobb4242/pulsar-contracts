/** Placeholder shipped in `.env.example`; it must not reach a real build. */
const PLACEHOLDER = "YOUR_CONTRACT_ID_HERE";

/** Variables the app cannot run without. Every other `VITE_*` one has a default. */
export const REQUIRED_ENV_VARS = ["VITE_CONTRACT_ID"] as const;

/** Throws an error naming every required variable that is unset or a placeholder. */
export function validateEnv(env: Record<string, string | undefined>): void {
  const missing = REQUIRED_ENV_VARS.filter((name) => {
    const value = env[name]?.trim();
    return !value || value === PLACEHOLDER;
  });
  if (missing.length > 0) {
    throw new Error(
      `Missing required environment variable(s): ${missing.join(", ")}. ` +
        "Copy frontend/.env.example to frontend/.env and set them " +
        '(see "Environment Variables" in frontend/README.md).'
    );
  }
}
