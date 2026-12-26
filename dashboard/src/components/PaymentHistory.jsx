// SPDX-License-Identifier: MIT
import React, { useCallback, useEffect, useState } from 'react';
import PaymentTable from './PaymentTable';

const API = process.env.REACT_APP_INDEXER_URL || 'http://localhost:3001';
const PAGE_SIZE = 20;
const STELLAR_NETWORK = (process.env.REACT_APP_STELLAR_NETWORK || 'testnet').toLowerCase() === 'mainnet' ? 'public' : 'testnet';
const explorerTxUrl = (txHash) => `https://stellar.expert/explorer/${STELLAR_NETWORK}/tx/${txHash}`;
const SORT_STORAGE_KEY = 'pulsar.paymentHistory.sort';
const SORT_FIELDS = [
  { field: 'created_at', label: 'Date' },
  { field: 'amount',     label: 'Amount' },
];
const DEFAULT_SORT = { field: 'created_at', order: 'desc' };

function loadSort() {
  try {
    const saved = JSON.parse(localStorage.getItem(SORT_STORAGE_KEY));
    if (
      saved &&
      SORT_FIELDS.some(f => f.field === saved.field) &&
      (saved.order === 'asc' || saved.order === 'desc')
    ) {
      return saved;
    }
  } catch (_) {
    // localStorage unavailable or corrupt; fall back to default.
  }
  return DEFAULT_SORT;
}

function saveSort(sort) {
  try {
    localStorage.setItem(SORT_STORAGE_KEY, JSON.stringify(sort));
  } catch (_) {
    // ignore storage failures
  }
}

function StatusBadge({ status }) {
  const cls = {
    Completed:         'badge badge-completed',
    PartiallyRefunded: 'badge badge-refunded',
    FullyRefunded:     'badge badge-refunded',
    Pending:           'badge badge-pending',
  }[status] || 'badge';
  return <span className={cls}>{status || 'Unknown'}</span>;
}

export default function PaymentHistory({ merchantAddress }) {
  const [payments,   setPayments]   = useState([]);
  const [loading,    setLoading]    = useState(false);
  const [error,      setError]      = useState(null);
  const [page,       setPage]       = useState(1);
  const [filterText, setFilterText] = useState('');
  const [sort,       setSort]       = useState(loadSort);

  const fetchPayments = useCallback(() => {
    if (!merchantAddress) return;
    setLoading(true);
    setError(null);
    const params = new URLSearchParams({
      sort_field: sort.field,
      sort_order: sort.order,
    });
    fetch(`${API}/events/payment_processed?${params}`)
      .then(r => {
        if (!r.ok) throw new Error(`Server responded ${r.status}`);
        return r.json();
      })
      .then(data => {
        const filtered = (Array.isArray(data) ? data : []).filter(e =>
          JSON.stringify(e.topics || '').includes(merchantAddress)
        );
        setPayments(filtered);
        setPage(1);
      })
      .catch(e => setError(e.message))
      .finally(() => setLoading(false));
  }, [merchantAddress, sort]);

  useEffect(() => { fetchPayments(); }, [fetchPayments]);

  const toggleSort = (field) => {
    setSort(prev => {
      const next = prev.field === field
        ? { field, order: prev.order === 'asc' ? 'desc' : 'asc' }
        : { field, order: 'desc' };
      saveSort(next);
      return next;
    });
  };

  /* Client-side filter by order ID / tx hash */
  const displayed = payments.filter(p => {
    if (!filterText) return true;
    const q = filterText.toLowerCase();
    return (
      (p.id          || '').toLowerCase().includes(q) ||
      (p.tx_hash     || '').toLowerCase().includes(q) ||
      (p.event_type  || '').toLowerCase().includes(q)
    );
  });

  const totalPages = Math.max(1, Math.ceil(displayed.length / PAGE_SIZE));
  const pageItems  = displayed.slice((page - 1) * PAGE_SIZE, page * PAGE_SIZE);

  return (
    <section aria-labelledby="payments-heading">
      <h2 id="payments-heading">Payment History</h2>
      <div className="payment-sort" role="group" aria-label="Sort payments">
        {SORT_FIELDS.map(({ field, label }) => {
          const active = sort.field === field;
          const arrow = active ? (sort.order === 'asc' ? '▲' : '▼') : '';
          return (
            <button
              key={field}
              type="button"
              className={active ? 'sort-header sort-active' : 'sort-header'}
              aria-sort={active ? (sort.order === 'asc' ? 'ascending' : 'descending') : 'none'}
              onClick={() => toggleSort(field)}
            >
              {label}
              {arrow && <span className="sort-indicator" aria-hidden="true"> {arrow}</span>}
            </button>
          );
        })}
      </div>
      {loading && <p>Loading...</p>}
      {error && <p role="alert">{error}</p>}
      <PaymentTable payments={payments} />
      {pageItems.length > 0 && (
        <ul className="payment-explorer-links">
          {pageItems.map((p, i) => (
            <li key={p.id || p.tx_hash || i}>
              {p.tx_hash ? (
                <a
                  href={explorerTxUrl(p.tx_hash)}
                  target="_blank"
                  rel="noopener noreferrer"
                  aria-label="View transaction on Stellar Explorer"
                >
                  {p.tx_hash}
                </a>
              ) : (
                <span>{p.id || 'Unknown'}</span>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
