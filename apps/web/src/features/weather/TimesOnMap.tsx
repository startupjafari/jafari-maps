import { AnalyticsBar } from '../analytics/AnalyticsBar';
import { Plate } from '../command/Plate';
import { AuroraBar } from '../sky/AuroraBar';
import { FlyersBar } from '../sky/FlyersBar';
import { TimeDock } from './TimeDock';
import { ValueUnderMouse } from './ValueUnderMouse';
import { WeatherBar } from './WeatherBar';
import { WindOnMap } from './WindOnMap';

/** What the map shows beyond itself, one under another. */
export default function TimesOnMap() {
  return (
    <>
      <div className="overs">
        <Plate />
        <WeatherBar />
        <AnalyticsBar />
        <WindOnMap />
        <FlyersBar />
        <AuroraBar />
      </div>
      <TimeDock />
      <ValueUnderMouse />
    </>
  );
}
