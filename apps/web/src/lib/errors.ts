import { t } from '../i18n';
import { ApiError } from './api';

/** Words for an error: what happened and what to do. Branches on the code of
 *  docs/API.md; the server's own message is for developers and is not shown. */
export function explain(e: unknown): { title: string; text?: string } {
  const d = t().errors;
  if (!(e instanceof ApiError)) return { title: d.server, text: d.serverText };
  switch (e.code) {
    case 'offline':
      return { title: d.offline, text: d.offlineText };
    case 'rate_limited':
      return { title: d.rate_limited, text: e.retryAfter ? d.rateText(e.retryAfter) : d.serverText };
    case 'preparing':
    case 'not_ready':
      return { title: d.preparing, text: d.preparingText };
    case 'overloaded':
    case 'timeout':
      return { title: d.overloaded, text: d.serverText };
    case 'outside_coverage':
      return { title: d.outside };
    case 'no_routing_data':
      return { title: t().world.noRoads, text: t().world.noRoadsText };
    case 'no_border_route':
      return { title: t().world.noWay, text: t().world.noWayText };
    case 'skill_closed':
      return { title: d.skillClosed, text: d.skillClosedText };
    case 'login_taken':
      return { title: d.loginTaken };
    case 'last_owner':
      return { title: d.lastOwner };
    case 'quota_exceeded':
      return { title: d.quota };
    case 'invalid_password':
      return { title: t().auth.weak };
    case 'managed_by_directory':
      return { title: d.directory, text: d.directoryText };
    case 'use_password_change':
      return { title: t().admin.users.ownPassword };
    case 'directory_unavailable':
      return { title: d.directoryDown, text: d.serverText };
    case 'totp_enabled':
      return { title: d.totpOn };
    case 'totp_disabled':
      return { title: d.totpOff };
    case 'bad_vehicle':
      return { title: t().route.badVehicle, text: t().route.badVehicleText };
    case 'no_profile':
      return { title: t().route.noProfile, text: t().route.noProfileText };
  }
  const known = problem(e.code);
  if (known) return { title: known.replace(/\.$/, '') };
  if (e.status === 401) return { title: d.unauthorized };
  if (e.status === 403) return { title: d.forbidden };
  if (e.status === 413) return { title: d.too_large };
  if (e.status >= 400 && e.status < 500) return { title: d.bad_request, text: d.bad_requestText };
  return { title: d.server, text: d.serverText };
}

/** Words for a code of the Data Center, the Data Engine and the updates: the same for a refusal, a failed job and the journal. */
export const problem = (code: string): string | undefined => {
  const { center, sources, updates } = t().admin;
  const all: Record<string, string> = { ...updates.problems, ...sources.problems, ...center.problems };
  return Object.hasOwn(all, code) ? all[code] : undefined;
};
