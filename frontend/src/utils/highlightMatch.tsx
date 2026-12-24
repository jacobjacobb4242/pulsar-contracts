// SPDX-License-Identifier: MIT
import React from "react";

/**
 * Returns a React node with the first occurrence of `query` in `text`
 * wrapped in a <mark> element for visual highlighting.
 */
export function highlightMatch(text: string, query: string): React.ReactNode {
  if (!query) return text;
  const idx = text.toLowerCase().indexOf(query.toLowerCase());
  if (idx === -1) return text;
  return (
    <>
      {text.slice(0, idx)}
      <mark className="search-highlight">{text.slice(idx, idx + query.length)}</mark>
      {text.slice(idx + query.length)}
    </>
  );
}
