// SPDX-License-Identifier: MIT
import React from "react";

/**
 * Escapes all regular expression metacharacters in a string so it can be
 * safely used inside a `RegExp` constructor.
 */
export function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/**
 * Returns a React node with the first occurrence of `query` in `text`
 * wrapped in a <mark> element for visual highlighting.
 */
export function highlightMatch(text: string, query: string): React.ReactNode {
  if (!query) return text;
  const escapedQuery = escapeRegExp(query);
  const regex = new RegExp(escapedQuery, "i");
  const match = regex.exec(text);
  if (!match) return text;
  const idx = match.index;
  return (
    <>
      {text.slice(0, idx)}
      <mark className="search-highlight">{text.slice(idx, idx + query.length)}</mark>
      {text.slice(idx + query.length)}
    </>
  );
}