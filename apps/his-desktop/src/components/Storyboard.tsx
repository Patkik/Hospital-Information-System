import type { SamplePatient } from "../data/samplePatients";

interface StoryboardProps {
  patient: SamplePatient;
  onQuickQrClick: () => void;
}

export function Storyboard({ patient, onQuickQrClick }: StoryboardProps) {
  const heightM = patient.heightCm / 100;
  const bmi = (patient.weightKg / (heightM * heightM)).toFixed(1);
  const weightLb = (patient.weightKg * 2.20462).toFixed(1);
  const hasSevereAllergy = !patient.allergies[0]?.startsWith("NKDA");

  return (
    <aside className="storyboard" aria-label="Patient Storyboard">
      <div className="storyboard-profile">
        <div className="avatar-badge" aria-hidden="true">
          {patient.initials}
        </div>
        <div>
          <h2 className="patient-name">{patient.fullName}</h2>
          <div className="meta-line">
            DOB: <strong>{patient.dob}</strong> ({patient.ageYears}y {patient.legalSex})
          </div>
          <div className="meta-line">
            MRN#: <strong>{patient.mrn}</strong>
          </div>
          <div className="meta-line">
            Acct#: <strong>{patient.accountNo}</strong>
          </div>
          <div className="badge-row">
            <span className="badge badge-info">✓ {patient.codeStatus}</span>
            <button type="button" className="btn-link" onClick={onQuickQrClick}>
              3+1 Check / QR
            </button>
          </div>
        </div>
      </div>

      {/* Allergies ALWAYS rendered first */}
      <section
        className={hasSevereAllergy ? "allergy-box allergy-alert" : "allergy-box allergy-clear"}
        aria-label="Allergies"
      >
        <div className="allergy-title">
          <span aria-hidden="true">{hasSevereAllergy ? "⚠" : "✓"}</span>{" "}
          <strong>Allergies</strong>
        </div>
        <ul>
          {patient.allergies.map((item) => (
            <li key={item}>{item}</li>
          ))}
        </ul>
      </section>

      <section className="storyboard-section">
        <h3>Admission &amp; Care Team</h3>
        <dl className="kv-list">
          <dt>Admitted</dt>
          <dd>
            {patient.admittedDate} (Day {patient.daysAdmitted})
          </dd>
          <dt>Unit / Room</dt>
          <dd>
            {patient.wardCode} • {patient.roomBed}
          </dd>
          <dt>Admitting Dx</dt>
          <dd>{patient.admittingDiagnosis}</dd>
          <dt>Attending</dt>
          <dd>{patient.attendingProvider}</dd>
          <dt>Contact</dt>
          <dd>{patient.contactSummary}</dd>
        </dl>
      </section>

      <section className="storyboard-section">
        <h3>Anthropometrics</h3>
        <div className="meta-line">
          Ht: <strong>{patient.heightCm} cm</strong> | Wt:{" "}
          <strong>
            {patient.weightKg.toFixed(1)} kg ({weightLb} lb)
          </strong>
        </div>
        <div className="meta-line">
          BMI: <strong>{bmi} kg/m²</strong>
        </div>
      </section>
    </aside>
  );
}
