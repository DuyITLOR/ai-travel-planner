'use client';

import { type ChangeEvent, useLayoutEffect, useRef, useState } from 'react';
import {
  caretAfterDigits,
  digitsBefore,
  formatAmountInput,
  groupThousands,
} from '@/lib/money-input';
import styles from './trips.module.css';

type Props = {
  id: string;
  name: string;
  defaultValue: string;
  placeholder?: string;
  invalid?: boolean;
  describedBy?: string;
};

/**
 * Ô nhập số đồng, tự chèn dấu chấm hàng nghìn khi gõ (`20.000.000`). Gửi đúng chuỗi đang hiện;
 * server action và api vẫn kiểm tra lại.
 */
export function MoneyInput({ id, name, defaultValue, placeholder, invalid, describedBy }: Props) {
  const [value, setValue] = useState(() => groupThousands(defaultValue));
  const ref = useRef<HTMLInputElement>(null);
  const caret = useRef<number | null>(null);

  useLayoutEffect(() => {
    if (caret.current !== null && ref.current === document.activeElement) {
      ref.current?.setSelectionRange(caret.current, caret.current);
    }
    caret.current = null;
  }, [value]);

  function onChange(e: ChangeEvent<HTMLInputElement>) {
    const raw = e.target.value;
    const native = e.nativeEvent;
    const pasted =
      native instanceof InputEvent &&
      (native.inputType === 'insertFromPaste' || native.inputType === 'insertFromDrop');
    const formatted = formatAmountInput(raw, pasted);
    const at = e.target.selectionStart ?? raw.length;
    // Giữ nguyên chuỗi đã dán thì con trỏ cũng ở nguyên chỗ.
    caret.current = formatted === raw ? at : caretAfterDigits(formatted, digitsBefore(raw, at));
    setValue(formatted);
  }

  return (
    <input
      ref={ref}
      id={id}
      name={name}
      className={styles.input}
      inputMode="numeric"
      autoComplete="off"
      placeholder={placeholder}
      value={value}
      onChange={onChange}
      aria-invalid={invalid ? true : undefined}
      aria-describedby={describedBy}
    />
  );
}
