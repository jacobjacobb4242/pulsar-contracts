// SPDX-License-Identifier: MIT
import React from 'react';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import axe from 'axe-core';
import AdminPanel from './AdminPanel';

expect.extend(toHaveNoViolations);

// Mock useAdminAuth hook
jest.mock('../hooks/useAdminAuth', () => ({
  useAdminAuth: () => ({
    adminAddress: 'GADMIN1234567890',
    isAdmin: true,
  }),
}));

describe('AdminPanel - merchant deactivation confirmation', () => {
  const mockFetchStats = jest.fn().mockResolvedValue({
    totalMerchants: 1,
    activeMerchants: 1,
    totalPayments: 0,
    totalVolume: '0',
  });

  const mockFetchMerchants = jest.fn().mockResolvedValue([
    {
      id: 'merchant-1',
      name: 'Test Merchant',
      address: 'GMERCHANT1234567890',
      active: true,
      createdAt: '2024-01-01T00:00:00.000Z',
    },
  ]);

  const mockDeactivateMerchant = jest.fn().mockResolvedValue(undefined);
  const mockTriggerCleanup = jest.fn().mockResolvedValue(undefined);

  const renderPanel = () =>
    render(
      <AdminPanel
        adminAddress="GADMIN1234567890"
        fetchStats={mockFetchStats}
        fetchMerchants={mockFetchMerchants}
        deactivateMerchant={mockDeactivateMerchant}
        triggerCleanup={mockTriggerCleanup}
      />
    );

  const goToMerchantsAndLoad = async () => {
    const merchantsTab = screen.getByRole('button', { name: /merchants/i });
    fireEvent.click(merchantsTab);

    const loadButton = await screen.findByRole('button', { name: /load merchants/i });
    fireEvent.click(loadButton);

    await screen.findByText('Test Merchant');
  };

  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('shows a confirmation dialog before deactivation and Cancel prevents the action', async () => {
    renderPanel();
    await goToMerchantsAndLoad();

    const deactivateButton = screen.getByRole('button', { name: /deactivate/i });
    fireEvent.click(deactivateButton);

    // Confirmation dialog should appear with merchant name and warning
    const dialogText = await screen.findByText(/deactivate test merchant\?/i);
    expect(dialogText).toBeInTheDocument();
    expect(screen.getByText(/this cannot be undone from this ui/i)).toBeInTheDocument();

    // Cancel should abort the action
    const cancelButton = screen.getByRole('button', { name: /cancel/i });
    fireEvent.click(cancelButton);

    expect(mockDeactivateMerchant).not.toHaveBeenCalled();

    await waitFor(() => {
      expect(screen.queryByText(/deactivate test merchant\?/i)).not.toBeInTheDocument();
    });
  });

  it('invokes deactivateMerchant when Confirm is clicked', async () => {
    renderPanel();
    await goToMerchantsAndLoad();

    const deactivateButton = screen.getByRole('button', { name: /deactivate/i });
    fireEvent.click(deactivateButton);

    await screen.findByText(/deactivate test merchant\?/i);

    const confirmButton = screen.getByRole('button', { name: /confirm/i });
    fireEvent.click(confirmButton);

    await waitFor(() => {
      expect(mockDeactivateMerchant).toHaveBeenCalledWith('merchant-1');
    });
  });

  describe('confirmation dialog accessibility', () => {
    const openDialog = async () => {
      renderPanel();
      await goToMerchantsAndLoad();

      const deactivateButton = screen.getByRole('button', { name: /deactivate/i });
      fireEvent.click(deactivateButton);

      const dialog = await screen.findByRole('dialog');
      return { deactivateButton, dialog };
    };

    it('exposes role="dialog" with aria-labelledby referencing the title', async () => {
      const { dialog } = await openDialog();

      expect(dialog).toHaveAttribute('role', 'dialog');
      const labelledBy = dialog.getAttribute('aria-labelledby');
      expect(labelledBy).toBeTruthy();

      const title = document.getElementById(labelledBy as string);
      expect(title).toBeInTheDocument();
      expect(title).toHaveTextContent(/deactivate test merchant\?/i);
    });

    it('moves focus to the first interactive element when the dialog opens', async () => {
      const { dialog } = await openDialog();

      const focusable = dialog.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
      );
      expect(focusable.length).toBeGreaterThan(0);
      expect(focusable[0]).toHaveFocus();
    });

    it('returns focus to the trigger when Cancel closes the dialog', async () => {
      const { deactivateButton } = await openDialog();

      fireEvent.click(screen.getByRole('button', { name: /cancel/i }));

      await waitFor(() => {
        expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
      });
      expect(deactivateButton).toHaveFocus();
    });

    it('returns focus to the trigger when Confirm closes the dialog', async () => {
      const { deactivateButton } = await openDialog();

      fireEvent.click(screen.getByRole('button', { name: /confirm/i }));

      await waitFor(() => {
        expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
      });
      expect(deactivateButton).toHaveFocus();
    });

    it('traps focus within the dialog with Tab and Shift+Tab', async () => {
      const { dialog } = await openDialog();

      const focusable = Array.from(
        dialog.querySelectorAll<HTMLElement>(
          'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])'
        )
      );
      expect(focusable.length).toBeGreaterThan(1);

      const first = focusable[0];
      const last = focusable[focusable.length - 1];

      // Focus starts on the first element
      expect(first).toHaveFocus();

      // Shift+Tab from the first element wraps to the last
      fireEvent.keyDown(first, { key: 'Tab', shiftKey: true });
      expect(last).toHaveFocus();

      // Tab from the last element wraps back to the first
      fireEvent.keyDown(last, { key: 'Tab' });
      expect(first).toHaveFocus();

      // Tab from a middle element moves to the next element inside the dialog
      if (focusable.length > 2) {
        fireEvent.keyDown(first, { key: 'Tab' });
        expect(focusable[1]).toHaveFocus();
      }
    });

    it('passes an axe-core scan while the dialog is open', async () => {
      const { dialog } = await openDialog();

      const results = await axe.run(dialog);
      expect(results.violations).toEqual([]);
    });
  });
});

describe('AdminPanel - DLQ tab', () => {
  const DAY_MS = 24 * 60 * 60 * 1000;

  const recentTimestamp = new Date(Date.now() - 2 * DAY_MS).toISOString();
  const oldTimestamp = new Date(Date.now() - 10 * DAY_MS).toISOString();

  const dlqEntries = [
    {
      id: 'dlq-1',
      merchantUrl: 'https://merchant-one.example.com/webhook',
      eventType: 'payment.completed',
      failedAt: recentTimestamp,
      attempts: 3,
    },
    {
      id: 'dlq-2',
      merchantUrl: 'https://merchant-two.example.com/webhook',
      eventType: 'payment.failed',
      failedAt: oldTimestamp,
      attempts: 5,
    },
  ];

  const mockFetchStats = jest.fn().mockResolvedValue({
    totalMerchants: 1,
    activeMerchants: 1,
    totalPayments: 0,
    totalVolume: '0',
  });

  const mockFetchMerchants = jest.fn().mockResolvedValue([]);
  const mockDeactivateMerchant = jest.fn().mockResolvedValue(undefined);
  const mockTriggerCleanup = jest.fn().mockResolvedValue(undefined);
  const mockFetchDlq = jest.fn().mockResolvedValue(dlqEntries);
  const mockReplayDlqEntry = jest.fn().mockResolvedValue(undefined);
  const mockDismissDlqEntry = jest.fn().mockResolvedValue(undefined);

  const renderPanel = () =>
    render(
      <AdminPanel
        adminAddress="GADMIN1234567890"
        fetchStats={mockFetchStats}
        fetchMerchants={mockFetchMerchants}
        deactivateMerchant={mockDeactivateMerchant}
        triggerCleanup={mockTriggerCleanup}
        fetchDlq={mockFetchDlq}
        replayDlqEntry={mockReplayDlqEntry}
        dismissDlqEntry={mockDismissDlqEntry}
      />
    );

  const goToDlqAndLoad = async () => {
    const dlqTab = screen.getByRole('button', { name: /dlq/i });
    fireEvent.click(dlqTab);

    const loadButton = await screen.findByRole('button', { name: /load dlq/i });
    fireEvent.click(loadButton);

    await screen.findByText('dlq-1');
  };

  beforeEach(() => {
    jest.clearAllMocks();
  });

  it('shows a badge with the DLQ depth when entries exist', async () => {
    renderPanel();

    const dlqTab = screen.getByRole('button', { name: /dlq/i });
    await waitFor(() => {
      expect(dlqTab).toHaveTextContent('2');
    });
  });

  it('renders DLQ entries with id, url, event type, fail timestamp and attempt count', async () => {
    renderPanel();
    await goToDlqAndLoad();

    expect(screen.getByText('dlq-1')).toBeInTheDocument();
    expect(screen.getByText('https://merchant-one.example.com/webhook')).toBeInTheDocument();
    expect(screen.getByText('payment.completed')).toBeInTheDocument();
    expect(screen.getByText(recentTimestamp)).toBeInTheDocument();
    expect(screen.getByText('3')).toBeInTheDocument();

    expect(screen.getByText('dlq-2')).toBeInTheDocument();
    expect(screen.getByText('https://merchant-two.example.com/webhook')).toBeInTheDocument();
    expect(screen.getByText('payment.failed')).toBeInTheDocument();
    expect(screen.getByText(oldTimestamp)).toBeInTheDocument();
    expect(screen.getByText('5')).toBeInTheDocument();
  });

  it('calls replayDlqEntry with the entry id when Replay is clicked', async () => {
    renderPanel();
    await goToDlqAndLoad();

    const replayButtons = screen.getAllByRole('button', { name: /replay/i });
    fireEvent.click(replayButtons[0]);

    await waitFor(() => {
      expect(mockReplayDlqEntry).toHaveBeenCalledWith('dlq-1');
    });
  });

  it('bulk-dismisses only entries older than 7 days', async () => {
    renderPanel();
    await goToDlqAndLoad();

    const dismissButton = screen.getByRole('button', { name: /dismiss.*7 days/i });
    fireEvent.click(dismissButton);

    await waitFor(() => {
      expect(mockDismissDlqEntry).toHaveBeenCalledWith('dlq-2');
    });
    expect(mockDismissDlqEntry).not.toHaveBeenCalledWith('dlq-1');
  });
});