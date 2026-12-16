import React, { useEffect, useRef } from 'react';
import { Icon, type IconName } from '../icons/Icon';

export interface ButtonProps {
  label?: string;
  onClick?: () => void;
  className?: string;
  icon?: IconName;
  only?: boolean;
  ariaLabel?: string;
  disabled?: boolean;
  pressed?: boolean;
}

export const Button: React.FC<ButtonProps> = ({
  label = '',
  onClick,
  className = '',
  icon,
  only = false,
  ariaLabel,
  disabled = false,
  pressed,
}) => {
  const accessible = ariaLabel || label;
  return (
    <button
      type="button"
      className={className}
      data-focus={accessible}
      aria-label={accessible}
      title={accessible}
      disabled={disabled}
      aria-pressed={pressed !== undefined ? Boolean(pressed) : undefined}
      onClick={onClick}
    >
      {icon ? <Icon name={icon} /> : null}
      {only ? null : label}
    </button>
  );
};

export const IconButton: React.FC<{
  icon: IconName;
  label: string;
  onClick?: () => void;
  className?: string;
  disabled?: boolean;
}> = ({ icon, label, onClick, className = '', disabled = false }) => (
  <Button
    label={label}
    icon={icon}
    only
    onClick={onClick}
    className={`iconbtn ${className}`.trim()}
    disabled={disabled}
  />
);

export const CheckInput: React.FC<{
  label: string;
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
  radio?: boolean;
  group?: string;
  indeterminate?: boolean;
}> = ({
  label,
  checked,
  onChange,
  disabled = false,
  radio = false,
  group = 'option',
  indeterminate = false,
}) => {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    if (ref.current) {
      ref.current.indeterminate = !radio && indeterminate;
    }
  }, [indeterminate, radio]);

  return (
    <input
      ref={ref}
      type={radio ? 'radio' : 'checkbox'}
      name={radio ? group : undefined}
      data-focus={label}
      aria-label={label}
      checked={checked}
      disabled={disabled}
      onChange={onChange}
    />
  );
};

export const OptionRow: React.FC<{
  label: string;
  checked: boolean;
  onChange: () => void;
  extra?: string;
  disabled?: boolean;
  radio?: boolean;
  group?: string;
}> = ({
  label,
  checked,
  onChange,
  extra = '',
  disabled = false,
  radio = false,
  group = 'option',
}) => (
  <label className={`option ${disabled ? 'disabled' : ''}`.trim()}>
    <CheckInput
      label={label}
      checked={checked}
      onChange={onChange}
      disabled={disabled}
      radio={radio}
      group={group}
    />
    <span>{label}</span>
    {extra ? <small className="muted">{extra}</small> : null}
  </label>
);

export const TextField: React.FC<{
  label: string;
  fieldKey: string;
  value: string;
  onChange: (val: string) => void;
  area?: boolean;
  placeholder?: string;
}> = ({ label, fieldKey, value, onChange, area = false, placeholder = '' }) => {
  const id = `field-${fieldKey}`;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {area ? (
        <textarea
          id={id}
          data-field={fieldKey}
          aria-label={label}
          autoComplete="off"
          rows={3}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      ) : (
        <input
          id={id}
          data-field={fieldKey}
          aria-label={label}
          autoComplete="off"
          value={value}
          placeholder={placeholder}
          onChange={(e) => onChange(e.target.value)}
        />
      )}
    </div>
  );
};

export const SelectField: React.FC<{
  label: string;
  fieldKey: string;
  value: string;
  options: string[];
  onChange: (val: string) => void;
}> = ({ label, fieldKey, value, options, onChange }) => {
  const id = `field-${fieldKey}`;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      <select
        id={id}
        data-field={fieldKey}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      >
        {options.map((opt) => (
          <option key={opt} value={opt}>
            {opt}
          </option>
        ))}
      </select>
    </div>
  );
};

export const Muted: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="muted wrap">{children}</div>
);

export const Para: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <p className="wrap">{children}</p>
);

export const Note: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="note">{children}</div>
);

export const Divider: React.FC = () => <div className="divider" />;
export const Spacer: React.FC = () => <span className="spacer" />;
