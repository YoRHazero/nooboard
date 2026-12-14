import { useEffect, useRef, useState, useCallback } from 'react';
import { backendRequest, getBackend } from '../../shared/backend';
import { handleAction } from '../../shared/action-feedback';
import { useSelectFilesMutation, type selectFiles } from './queries/useSelectFilesMutation';
import { useSendFilesMutation } from './queries/useSendFilesMutation';

type Selection = Awaited<ReturnType<typeof selectFiles>>;
function discard(token: string) {
  void backendRequest({ type: 'discardFiles', data: { token } }, 'done').catch(() => {});
}

// Paths stay with the host. Both the picker and an OS drop stage a parcel;
// only an explicit Send can submit it to the current set of recipients.
export function useParcel(targets: readonly string[]) {
  const [selection, setSelection] = useState<Selection>();
  const [over, setOver] = useState(false);
  const pick = useSelectFilesMutation();
  const send = useSendFilesMutation();
  const mounted = useRef(false);
  const busy = useRef(false);
  const current = useRef<Selection | undefined>(undefined);
  const { mutateAsync: select } = pick;
  const prepare = useCallback(
    async (drop: boolean) => {
      if (busy.current) return;
      busy.current = true;
      try {
        const next = await handleAction(() => select(drop));
        if (!next?.token) return;
        if (!mounted.current) {
          discard(next.token);
          return;
        }
        current.current = next;
        setSelection(next);
      } finally {
        busy.current = false;
      }
    },
    [select],
  );

  useEffect(() => {
    mounted.current = true;
    let disposed = false;
    const backend = getBackend();
    const stop = backend
      .onFileDrop?.((event) => {
        if (disposed) return;
        const blocked = busy.current || document.querySelector('[role="dialog"], [role="menu"]');
        setOver(!blocked && (event.type === 'enter' || event.type === 'over'));
        if (!blocked && event.type === 'drop' && event.paths.length) void prepare(true);
      })
      .catch(() => undefined);
    return () => {
      mounted.current = false;
      disposed = true;
      if (current.current) discard(current.current.token);
      void stop?.then((remove) => remove?.());
    };
  }, [prepare]);

  const submit = async () => {
    if (!selection || busy.current) return;
    busy.current = true;
    try {
      await handleAction(async () => {
        await send.mutateAsync({ token: selection.token, targets });
        current.current = undefined;
        setSelection(undefined);
      });
    } finally {
      busy.current = false;
    }
  };
  function clear() {
    if (!selection || busy.current) return;
    discard(selection.token);
    current.current = undefined;
    setSelection(undefined);
  }
  return {
    selection,
    over,
    busy: pick.isPending || send.isPending,
    choose: () => prepare(false),
    clear,
    submit,
  };
}
