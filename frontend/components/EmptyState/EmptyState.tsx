// SPDX-License-Identifier: MIT
import React from 'react';
import type { Meta, StoryObj } from '@storybook/react';
import { EmptyState } from './EmptyState';

// NOTE: Full Storybook integration (config, docs, and stories wiring) is
// tracked under DOC-021. These stories are provided ahead of that work so the
// component variants are documented and reviewable.

const meta: Meta<typeof EmptyState> = {
  title: 'Components/EmptyState/EmptyState',
  component: EmptyState,
  tags: ['autodocs'],
  argTypes: {
    title: { control: 'text' },
    message: { control: 'text' },
    ctaLabel: { control: 'text' },
    onCta: { action: 'ctaClicked' },
    className: { control: 'text' },
  },
};

export default meta;

type Story = StoryObj<typeof EmptyState>;

export const Default: Story = {
  args: {
    title: 'Nothing here yet',
    message: 'There is no data to display right now.',
  },
};

export const WithCta: Story = {
  args: {
    title: 'No payments found',
    message: 'Create your first payment to see it listed here.',
    ctaLabel: 'Create payment',
    onCta: () => {},
  },
};

export const CustomClassName: Story = {
  args: {
    title: 'No results',
    message: 'Try adjusting your search or filters.',
    className: 'empty-state empty-state--compact',
  },
};
</｜｜DSML｜｜ parameter>
</｜｜DSML｜｜ invoke>
</｜｜DSML｜｜ calls>