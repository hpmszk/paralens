"use client";

import { Fragment, useMemo, useState } from "react";

export interface Column<T> {
  key: string;
  label: string;
  /** Right-aligned numeric value used for sorting. `null` means unread. */
  sortValue?: (row: T) => number | null;
  render: (row: T) => React.ReactNode;
  help?: string;
  align?: "left" | "right";
}

export interface DataTableProps<T> {
  rows: T[];
  columns: Column<T>[];
  rowKey: (row: T) => string;
  initialSort?: string;
  pageSize?: number;
  /** Rendered when a row is expanded. Omit to disable expansion. */
  expand?: (row: T) => React.ReactNode;
  /** Marks a row as belonging to the subset under discussion. */
  emphasize?: (row: T) => boolean;
  empty?: React.ReactNode;
}

/**
 * The product's one table.
 *
 * Sticky headers, sortable columns, expandable rows, tabular numerals. One
 * behaviour is load-bearing and easy to get wrong: **unread values sort last in
 * both directions.** A recipient whose position could not be read is not a
 * recipient with no position, and a leverage column that floated the unmeasured
 * to the top when sorted ascending would present them as unlevered.
 */
export function DataTable<T>({
  rows,
  columns,
  rowKey,
  initialSort,
  pageSize = 25,
  expand,
  emphasize,
  empty,
}: DataTableProps<T>) {
  const [sort, setSort] = useState<string | undefined>(initialSort);
  const [descending, setDescending] = useState(true);
  const [page, setPage] = useState(0);
  const [open, setOpen] = useState<Set<string>>(new Set());

  const sorted = useMemo(() => {
    const column = columns.find((c) => c.key === sort);
    if (!column?.sortValue) return rows;
    return [...rows].sort((left, right) => {
      const a = column.sortValue!(left);
      const b = column.sortValue!(right);
      if (a == null && b == null) return 0;
      if (a == null) return 1;
      if (b == null) return -1;
      return descending ? b - a : a - b;
    });
  }, [rows, columns, sort, descending]);

  const pageCount = Math.max(1, Math.ceil(sorted.length / pageSize));
  const current = Math.min(page, pageCount - 1);
  const visible = sorted.slice(current * pageSize, current * pageSize + pageSize);

  const toggleSort = (key: string) => {
    if (key === sort) setDescending((value) => !value);
    else {
      setSort(key);
      setDescending(true);
    }
    setPage(0);
  };

  const toggleRow = (key: string) =>
    setOpen((previous) => {
      const next = new Set(previous);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });

  if (!rows.length && empty) return <>{empty}</>;

  return (
    <>
      <div className="table-wrap">
        <table className="dt">
          <thead>
            <tr>
              {columns.map((column) => (
                <th
                  key={column.key}
                  scope="col"
                  title={column.help}
                  style={column.align === "left" ? { textAlign: "left" } : undefined}
                  aria-sort={
                    sort === column.key
                      ? descending
                        ? "descending"
                        : "ascending"
                      : undefined
                  }
                >
                  {column.sortValue ? (
                    <button type="button" onClick={() => toggleSort(column.key)}>
                      {column.label}
                      {sort === column.key && (
                        <span aria-hidden>{descending ? "↓" : "↑"}</span>
                      )}
                    </button>
                  ) : (
                    column.label
                  )}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {visible.map((row) => {
              const key = rowKey(row);
              const isOpen = open.has(key);
              return (
                <Fragment key={key}>
                  <tr data-expanded={isOpen}>
                    {columns.map((column, index) => (
                      <td
                        key={column.key}
                        style={
                          column.align === "left" || index === 0
                            ? { textAlign: "left" }
                            : undefined
                        }
                        className={
                          emphasize?.(row) && index === 0 ? "cell-em" : undefined
                        }
                      >
                        {index === 0 && expand ? (
                          <button
                            type="button"
                            className="row-toggle"
                            onClick={() => toggleRow(key)}
                            aria-expanded={isOpen}
                          >
                            <span className="row-caret" data-open={isOpen} aria-hidden>
                              ›
                            </span>
                            {column.render(row)}
                          </button>
                        ) : (
                          column.render(row)
                        )}
                      </td>
                    ))}
                  </tr>
                  {isOpen && expand && (
                    <tr>
                      <td className="expand-cell" colSpan={columns.length}>
                        <div className="expand-inner">{expand(row)}</div>
                      </td>
                    </tr>
                  )}
                </Fragment>
              );
            })}
          </tbody>
        </table>
      </div>

      <div className="pager">
        <span>
          {sorted.length === 0
            ? "No rows"
            : `${current * pageSize + 1}–${Math.min(
                (current + 1) * pageSize,
                sorted.length,
              )} of ${sorted.length}`}
        </span>
        {pageCount > 1 && (
          <span className="pager-group">
            <button
              type="button"
              className="control"
              onClick={() => setPage((value) => Math.max(0, value - 1))}
              disabled={current === 0}
            >
              Previous
            </button>
            <span style={{ padding: "0 4px" }}>
              {current + 1} / {pageCount}
            </span>
            <button
              type="button"
              className="control"
              onClick={() => setPage((value) => Math.min(pageCount - 1, value + 1))}
              disabled={current >= pageCount - 1}
            >
              Next
            </button>
          </span>
        )}
      </div>
    </>
  );
}

/** One field inside an expanded row. */
export function ExpandField({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div className="expand-field">
      <div className="expand-label">{label}</div>
      <div className="expand-value">{children}</div>
    </div>
  );
}
