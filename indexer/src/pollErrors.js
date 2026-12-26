/**
 * Consecutive poll-error tracking for the indexer (BE-062).
 *
 * Counts back-to-back poll failures. Once the threshold is reached the
 * caller is told to escalate (critical alert + optional exit so the
 * orchestrator restarts the container). A successful poll resets the count.
 */

const DEFAULT_MAX_CONSECUTIVE_ERRORS = 10;

function parseThreshold(raw) {
  const n = Number(raw);
  return Number.isInteger(n) && n > 0 ? n : DEFAULT_MAX_CONSECUTIVE_ERRORS;
}

function createPollErrorTracker(threshold = DEFAULT_MAX_CONSECUTIVE_ERRORS) {
  let consecutiveErrors = 0;
  return {
    /** Record a failed poll. Returns true once the threshold is reached. */
    recordError() {
      consecutiveErrors += 1;
      return consecutiveErrors >= threshold;
    },
    recordSuccess() {
      consecutiveErrors = 0;
    },
    get count() {
      return consecutiveErrors;
    },
    threshold,
  };
}

module.exports = {
  DEFAULT_MAX_CONSECUTIVE_ERRORS,
  parseThreshold,
  createPollErrorTracker,
};
