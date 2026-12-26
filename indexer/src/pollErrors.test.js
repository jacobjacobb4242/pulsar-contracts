const { test } = require('node:test');
const assert = require('node:assert/strict');
const {
  DEFAULT_MAX_CONSECUTIVE_ERRORS,
  parseThreshold,
  createPollErrorTracker,
} = require('./pollErrors');

test('does not escalate below the threshold', () => {
  const t = createPollErrorTracker(3);
  assert.equal(t.recordError(), false);
  assert.equal(t.recordError(), false);
  assert.equal(t.count, 2);
});

test('escalates once the threshold is reached', () => {
  const t = createPollErrorTracker(3);
  t.recordError();
  t.recordError();
  assert.equal(t.recordError(), true);
});

test('successful poll resets the counter', () => {
  const t = createPollErrorTracker(2);
  t.recordError();
  t.recordSuccess();
  assert.equal(t.count, 0);
  assert.equal(t.recordError(), false);
});

test('threshold parsing falls back to the default', () => {
  assert.equal(parseThreshold(undefined), DEFAULT_MAX_CONSECUTIVE_ERRORS);
  assert.equal(parseThreshold('abc'), DEFAULT_MAX_CONSECUTIVE_ERRORS);
  assert.equal(parseThreshold('0'), DEFAULT_MAX_CONSECUTIVE_ERRORS);
  assert.equal(parseThreshold('5'), 5);
});
