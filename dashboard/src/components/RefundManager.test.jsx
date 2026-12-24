import React from 'react';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import '@testing-library/jest-dom';
import { axe, toHaveNoViolations } from 'jest-axe';
import RefundManager from './RefundManager';

expect.extend(toHaveNoViolations);

const MERCHANT_ADDRESS = '0x1234567890abcdef1234567890abcdef12345678';

describe('RefundManager', () => {
  beforeEach(() => {
    global.fetch = jest.fn();
  });

  afterEach(() => {
    jest.resetAllMocks();
  });

  it('renders the Refund Management heading and form fields', () => {
    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    expect(
      screen.getByRole('heading', { name: /refund management/i })
    ).toBeInTheDocument();

    expect(screen.getByLabelText(/payment id/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/refund amount/i)).toBeInTheDocument();
    expect(screen.getByLabelText(/reason/i)).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: /process refund/i })
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /reset/i })).toBeInTheDocument();
  });

  it('submits a valid refund, calls fetch with the expected POST body, and shows success message', async () => {
    global.fetch.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ success: true, refundId: 'refund-123' }),
    });

    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    fireEvent.change(screen.getByLabelText(/payment id/i), {
      target: { value: 'pay-abc-123' },
    });
    fireEvent.change(screen.getByLabelText(/refund amount/i), {
      target: { value: '25.5' },
    });
    fireEvent.change(screen.getByLabelText(/reason/i), {
      target: { value: 'Customer requested refund' },
    });

    fireEvent.click(screen.getByRole('button', { name: /process refund/i }));

    await waitFor(() => {
      expect(global.fetch).toHaveBeenCalledTimes(1);
    });

    const [url, options] = global.fetch.mock.calls[0];
    expect(url).toMatch(/refund/i);
    expect(options.method).toBe('POST');
    expect(options.headers).toEqual(
      expect.objectContaining({ 'Content-Type': 'application/json' })
    );

    const body = JSON.parse(options.body);
    expect(body).toEqual(
      expect.objectContaining({
        paymentId: 'pay-abc-123',
        amount: 25.5,
        reason: 'Customer requested refund',
        merchantAddress: MERCHANT_ADDRESS,
      })
    );

    expect(await screen.findByRole('status')).toHaveTextContent(
      /refund.*success|success.*refund/i
    );
  });

  it('shows validation errors for empty fields and prevents submission', async () => {
    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    fireEvent.click(screen.getByRole('button', { name: /process refund/i }));

    expect(await screen.findByText(/payment id.*required/i)).toBeInTheDocument();
    expect(screen.getByText(/amount.*required/i)).toBeInTheDocument();
    expect(global.fetch).not.toHaveBeenCalled();
  });

  it('shows validation errors for invalid amount and prevents submission', async () => {
    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    fireEvent.change(screen.getByLabelText(/payment id/i), {
      target: { value: 'pay-abc-123' },
    });
    fireEvent.change(screen.getByLabelText(/refund amount/i), {
      target: { value: '-10' },
    });
    fireEvent.change(screen.getByLabelText(/reason/i), {
      target: { value: 'Invalid amount test' },
    });

    fireEvent.click(screen.getByRole('button', { name: /process refund/i }));

    expect(
      await screen.findByText(/amount.*(positive|valid|greater)/i)
    ).toBeInTheDocument();
    expect(global.fetch).not.toHaveBeenCalled();
  });

  it('renders an alert with the error message when the server responds with an error', async () => {
    global.fetch.mockResolvedValueOnce({
      ok: false,
      status: 400,
      json: async () => ({ error: 'Payment not found' }),
    });

    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    fireEvent.change(screen.getByLabelText(/payment id/i), {
      target: { value: 'pay-missing' },
    });
    fireEvent.change(screen.getByLabelText(/refund amount/i), {
      target: { value: '10' },
    });
    fireEvent.change(screen.getByLabelText(/reason/i), {
      target: { value: 'Testing error path' },
    });

    fireEvent.click(screen.getByRole('button', { name: /process refund/i }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(/payment not found/i);
  });

  it('clears the form and status when Reset is clicked', async () => {
    global.fetch.mockResolvedValueOnce({
      ok: true,
      json: async () => ({ success: true }),
    });

    render(<RefundManager merchantAddress={MERCHANT_ADDRESS} />);

    const paymentIdInput = screen.getByLabelText(/payment id/i);
    const amountInput = screen.getByLabelText(/refund amount/i);
    const reasonInput = screen.getByLabelText(/reason/i);

    fireEvent.change(paymentIdInput, { target: { value: 'pay-abc-123' } });
    fireEvent.change(amountInput, { target: { value: '25' } });
    fireEvent.change(reasonInput, { target: { value: 'Some reason' } });

    fireEvent.click(screen.getByRole('button', { name: /process refund/i }));

    await screen.findByRole('status');

    fireEvent.click(screen.getByRole('button', { name: /reset/i }));

    expect(paymentIdInput).toHaveValue('');
    expect(amountInput).toHaveValue(null);
    expect(reasonInput).toHaveValue('');
    expect(screen.queryByRole('status')).not.toBeInTheDocument();
  });

  it('has no accessibility violations', async () => {
    const { container } = render(
      <RefundManager merchantAddress={MERCHANT_ADDRESS} />
    );

    expect(await axe(container)).toHaveNoViolations();
  });
});