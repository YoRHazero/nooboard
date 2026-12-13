import { useSnapshot } from '../../shared/queries/useBackendSnapshotQuery';
import { useActionFeedback } from '../../shared/action-feedback';
import { useSendCurrentMutation } from '../transfers/queries/useSendCurrentMutation';
import { useI18n } from '../../shared/i18n/react';
import { AddressBook } from './AddressBook';
import { AnimatePresence, motion, useIsPresent } from 'motion/react';
import { useWorkspaceMotion } from '../settings';
import { useContext, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Receipt, useReceipt } from './Receipt';
import { usePendingTargets } from '../transfers/queries/useSelectTargetsMutation';
import { Check, Send, Eye, EyeOff, ChevronDown, Type, Plus, File, Image } from 'lucide-react';
import { DeviceIcon, canSend, shortNoobId } from '../devices/index';
import { Button, IconButton } from '../../shared/ui/controls';
import { characterCount, clockTime } from '../../shared/ui/text';
import { TargetPicker } from '../transfers/index';
import { SendPad } from './SendPad';

function PickerSurface({ children, reduced }: { children: ReactNode; reduced: boolean }) {
  const present = useIsPresent();
  return (
    <motion.div
      className="picker-surface"
      inert={!present}
      initial={{ scale: reduced ? 1 : 0.78, y: reduced ? 0 : 24, opacity: 0 }}
      animate={{ scale: 1, y: 0, opacity: 1 }}
      exit={{ scale: reduced ? 1 : 0.78, y: reduced ? 0 : 24, opacity: 0 }}
      transition={
        reduced
          ? { duration: 0 }
          : {
              type: 'spring',
              stiffness: 480,
              damping: 35,
              delay: present ? 0.105 : 0,
              opacity: { duration: present ? 0.16 : 0.12, delay: present ? 0.105 : 0 },
            }
      }
    >
      {children}
    </motion.div>
  );
}

export function ClipboardPanel({
  inline = false,
  onDevices,
  onTransfers,
}: {
  inline?: boolean;
  onDevices?: () => void;
  onTransfers?: (key: string) => void;
}) {
  const sendCurrentMutation = useSendCurrentMutation();

  const { t } = useI18n();
  const session = useSnapshot((s) => s.session);
  const current = useSnapshot((s) => s.current);
  const peers = useSnapshot((s) => s.peers);
  const manualTargets = useSnapshot((s) => s.manualTargets);
  const settings = useSnapshot((s) => s.settings);
  const { execute } = useActionFeedback([sendCurrentMutation]);
  const [choosing, setChoosing] = useState(false);
  const pendingTargets = usePendingTargets(session);
  const displayed = pendingTargets ?? manualTargets;
  const receipt = useReceipt();
  const sent = sendCurrentMutation.data;
  const delivered =
    receipt?.kind === 'sent' &&
    receipt.state === 'applied' &&
    sent &&
    receipt.messageId?.session === sent.session &&
    receipt.messageId.sequence === sent.sequence &&
    sendCurrentMutation.variables?.revision === current.revision;
  const desk = useContext(AddressBook);
  const inspect = desk?.inspect;
  const support = inline ? desk?.support : null;
  useLayoutEffect(() => {
    if (!inspect || !inline || !choosing) return;
    inspect(true);
    return () => inspect(false);
  }, [inspect, inline, choosing]);
  const [privateView, mask] = useState(false);
  const reduced = !useWorkspaceMotion();
  const picker = useRef<HTMLButtonElement>(null);
  const tray = useRef<HTMLElement>(null);
  const closePicker = () => {
    setChoosing(false);
    picker.current?.focus({ preventScroll: true });
  };
  useLayoutEffect(() => {
    if (!inline || !choosing) return;
    const outside = (event: Event) => {
      const target = event.target;
      if (
        !(target instanceof Node) ||
        picker.current?.contains(target) ||
        tray.current?.contains(target)
      )
        return;
      setChoosing(false);
    };
    const escape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !event.defaultPrevented && !event.isComposing) {
        event.preventDefault();
        closePicker();
      }
    };
    document.addEventListener('pointerdown', outside, true);
    document.addEventListener('focusin', outside);
    document.addEventListener('keydown', escape);
    return () => {
      document.removeEventListener('pointerdown', outside, true);
      document.removeEventListener('focusin', outside);
      document.removeEventListener('keydown', escape);
    };
  }, [inline, choosing]);
  const selected = peers.filter((p) => displayed.includes(p.noobId));
  const available = selected.filter(canSend).length;
  const image = current.kind === 'Image';
  const files = current.kind === 'Files';
  const text = current.kind === 'Text' ? current.text : '';
  const source = peers.find((p) => p.noobId === current.sourceNoobId);
  const sourceLabel =
    current.source === 'local'
      ? t('history:localCopy')
      : source
        ? `${source.deviceName} · ${shortNoobId(source.noobId, peers)}`
        : t('home:fromPeer');
  const blocked =
    choosing ||
    !!pendingTargets ||
    sendCurrentMutation.isPending ||
    !available ||
    settings.paused ||
    (!text && !image && !files);
  useLayoutEffect(() => {
    if (blocked) support?.press(false);
  }, [blocked, support]);
  const sendNotice = settings.paused
    ? t('common:paused')
    : !peers.length
      ? t('common:unpaired')
      : !selected.length
        ? t('common:noSelection')
        : available < selected.length
          ? t('home:partialAvailable', { count: available })
          : null;
  return (
    <section className={inline ? 'clipboard-card' : 'clipboard-legacy'}>
      <div className={inline ? 'writing-area' : 'clipboard-legacy'}>
        <div className="stage-panel__meta">
          {inline &&
            (image ? <Image size={17} /> : files ? <File size={17} /> : <Type size={17} />)}
          <span className="clipboard-source" title={sourceLabel}>
            {sourceLabel} · {clockTime(current.copiedAt)}
          </span>
          <span>
            {image
              ? t('transfers:image')
              : files
                ? t('transfers:fileList', { count: current.files?.length ?? 0 })
                : t('common:characters', { count: characterCount(text) })}
          </span>
          {inline && (
            <IconButton
              label={privateView ? t('home:show') : t('home:hide')}
              onClick={() => mask(!privateView)}
            >
              {privateView ? <EyeOff size={16} /> : <Eye size={16} />}
            </IconButton>
          )}
        </div>
        <div
          key={privateView ? 'masked' : current.revision}
          className={`clip-preview ${text.length > 120 ? 'is-long' : ''}`}
        >
          {privateView ? (
            <button type="button" className="text-button unmask" onClick={() => mask(false)}>
              <EyeOff size={17} />
              {t('home:show')}
            </button>
          ) : image ? (
            <div className="clipboard-image">
              {current.preview ? (
                <img src={current.preview} alt={t('transfers:imagePreview')} />
              ) : (
                <Image size={38} strokeWidth={1} />
              )}
              <span>
                {current.imageWidth && current.imageHeight
                  ? `${current.imageWidth} × ${current.imageHeight}`
                  : t('transfers:image')}
              </span>
            </div>
          ) : files ? (
            <ul className="clipboard-files" aria-label={t('transfers:files')}>
              {current.files?.map((name, index) => (
                <li key={index}>
                  <File size={17} />
                  <span>{name}</span>
                </li>
              ))}
            </ul>
          ) : (
            <pre className="clipboard-sheet" tabIndex={0} aria-label={t('home:clipboardText')}>
              {text ||
                (current.kind === 'Sensitive'
                  ? t('home:sensitive')
                  : current.kind === 'Unsupported'
                    ? t('home:unsupported')
                    : current.kind === 'TooLarge'
                      ? t('home:tooLarge')
                      : t('common:emptyClipboard'))}
            </pre>
          )}
        </div>
      </div>
      <div className="clipboard-footer">
        <div className="stage-panel__actions">
          {!peers.length && onDevices ? (
            <Button onClick={onDevices}>
              <Plus size={16} />
              {t('devices:add')}
            </Button>
          ) : (
            <button
              ref={picker}
              className="text-button clipboard-targets"
              disabled={!peers.length && !choosing}
              aria-expanded={choosing}
              onClick={() => setChoosing((open) => !open)}
              aria-label={[
                t('home:chooseTargets'),
                ...selected.map(
                  (peer) => peer.deviceName + ' · ' + shortNoobId(peer.noobId, peers),
                ),
              ].join(' ')}
            >
              {inline && (
                <span className="address-heading">
                  {selected.length
                    ? t('home:sendTo', { count: selected.length })
                    : t('home:chooseDevices')}
                  <ChevronDown size={15} />
                </span>
              )}
              {inline && selected.length > 0 ? (
                <span className="selected-peers">
                  {selected.slice(0, 2).map((peer) => (
                    <motion.span
                      key={peer.noobId}
                      className="target-chip"
                      initial={reduced ? false : { y: 5 }}
                      animate={{ y: 0 }}
                      title={peer.deviceName + ' · ' + shortNoobId(peer.noobId, peers)}
                    >
                      <span className="peer-symbol">
                        <DeviceIcon size={18} platform={peer.platform} />
                        <i
                          className={canSend(peer) ? 'can-send' : ''}
                          title={canSend(peer) ? t('common:canReceive') : t('common:unavailable')}
                        />
                      </span>
                      <span className="target-name">
                        {peer.deviceName}
                        <code>{shortNoobId(peer.noobId, peers)}</code>
                      </span>
                    </motion.span>
                  ))}
                  {selected.length > 2 && (
                    <span className="address-extra">+{selected.length - 2}</span>
                  )}
                </span>
              ) : inline ? null : selected.length ? (
                t('home:sendTo', { count: selected.length })
              ) : (
                t('home:chooseDevices')
              )}
              {!inline && <ChevronDown size={13} />}
            </button>
          )}
          <button
            type="button"
            className={support ? 'send-key' : 'button button--primary'}
            onLostPointerCapture={() => support?.press(false)}
            onPointerDown={(e) => {
              if (e.isPrimary && e.button === 0) support?.press(true);
            }}
            onPointerLeave={() => support?.press(false)}
            onPointerCancel={() => support?.press(false)}
            onPointerUp={() => support?.press(false)}
            onKeyDown={(e) => {
              if (e.key === ' ' || e.key === 'Enter') support?.press(true);
            }}
            onKeyUp={() => support?.press(false)}
            onBlur={() => support?.press(false)}
            disabled={blocked}
            onClick={() =>
              execute(() =>
                sendCurrentMutation.mutateAsync({
                  session,
                  revision: current.revision,
                  targets: [...manualTargets],
                }),
              )
            }
          >
            <span className={support ? 'send-sign' : undefined}>
              {support && <SendPad />}
              <span className="send-label">
                {image
                  ? t('transfers:sendImage')
                  : files
                    ? t('transfers:sendFiles')
                    : t('home:sendText')}
                {delivered ? <Check size={18} /> : <Send size={17} />}
              </span>
            </span>
          </button>
        </div>
        <div className="field-note" role="status">
          {pendingTargets ? (
            t('common:saving')
          ) : inline && receipt && onTransfers ? (
            <Receipt latest={receipt} onTransfers={onTransfers} />
          ) : (
            sendNotice
          )}
        </div>
      </div>
      <AnimatePresence initial={false}>
        {choosing && inline && (
          <PickerSurface reduced={reduced}>
            <TargetPicker live={displayed} tray={tray} onClose={closePicker} />
          </PickerSurface>
        )}
      </AnimatePresence>
      {choosing && !inline && <TargetPicker onClose={closePicker} />}
    </section>
  );
}
