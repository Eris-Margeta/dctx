// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali

import { expect, test } from 'bun:test';

const readConfig = (relative: string) => Bun.file(new URL(relative, import.meta.url)).json();

test('native desktop bundle targets are declared only in their platform overrides', async () => {
  const [packageConfig, shared, macos, linux] = await Promise.all([
    readConfig('../package.json'),
    readConfig('../src-tauri/tauri.conf.json'),
    readConfig('../src-tauri/tauri.macos.conf.json'),
    readConfig('../src-tauri/tauri.linux.conf.json'),
  ]);
  expect(packageConfig.os).toEqual(['darwin', 'linux']);
  expect(shared.bundle.active).toBe(false);
  expect(shared.bundle.targets).toBeUndefined();
  expect(shared.bundle.windows).toBeUndefined();
  expect(shared.app.windows[0].label).toBe('main');
  expect(macos.bundle).toEqual({ active: true, targets: ['app', 'dmg'] });
  expect(linux.bundle).toEqual({ active: true, targets: ['appimage', 'deb', 'rpm'] });
});
